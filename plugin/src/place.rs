//! A layout as changes to the drawing: the sheets' edges and each copy as its original objects, turned and moved.
use std::collections::{BTreeMap, BTreeSet};

use nest::{Geometry, Layout, Object, Role, Settings};
use ocs_plugin_api::drawing::{DrawingChange, DrawingObject, LayerDef, ObjectColor, Shape};
use ocs_plugin_api::host::HostApi;
use serde_json::{Value, json};

use crate::run::Run;
use crate::{read, write};

const SHEET_LAYER: &str = "NEST_SHEET";
/// The longest name of a layer.
const LONGEST: usize = 255;

/// The handles of the nested objects that are gone or differ from what was nested.
pub fn changed(
    objects: &[Object],
    settings: &Settings,
    before: &[DrawingObject],
    now: &[DrawingObject],
) -> Vec<String> {
    let now: BTreeMap<_, _> = now.iter().map(|object| (&object.handle, object)).collect();
    let pairs = objects.iter().zip(before).filter(|(object, _)| takes_part(object, settings));
    pairs.filter(|(_, old)| now.get(&old.handle) != Some(old)).map(|(object, _)| object.handle.clone()).collect()
}

/// The beginning of a new layer's description; its original's name follows.
const COPIES_OF: &str = "Copies of ";

/// As the program compares the names of layers: letter by letter, and no other letter becomes an ASCII one. `ß` is not
/// `SS`, and a blank at the end counts.
fn key(layer: &str) -> String {
    let upper = |c: char| {
        let mut upper = c.to_uppercase();
        match (upper.next(), upper.next()) {
            (Some(one), None) if c.is_ascii() || !one.is_ascii() => one,
            _ => c,
        }
    };
    layer.chars().map(upper).collect()
}

/// The names of the layers on the sheets, by the `key` of the originals' layers. No two of these share one, nor does one
/// get a layer of the drawing that has the copies of another.
pub struct Names(BTreeMap<String, String>);

impl Names {
    fn new<'a>(used: impl Iterator<Item = &'a str>, layers: &[LayerDef]) -> Self {
        // A layer of an attached drawing has a `|` in its name, which a new one can't have, and parts on a layer called
        // "Sheet" don't go to the layer of the sheets' edges. The program trims the name of a new one.
        let usual = |layer: &str| {
            let name = format!("{}{}", read::OWN_LAYERS, layer.replace('|', "_"));
            let name = name.trim_end();
            if key(name) == SHEET_LAYER { format!("{name}_LAYER") } else { name.to_owned() }
        };
        let is_plain = |layer: &str| usual(layer).strip_prefix(read::OWN_LAYERS) == Some(layer);
        let mut used: Vec<&str> = used.collect();
        used.sort_by_key(|layer| !is_plain(layer));
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        for layer in used {
            if names.contains_key(&key(layer)) {
                continue;
            }
            let is_free = |name: &String| {
                let there = layers.iter().find(|there| key(&there.name) == key(name));
                let whose =
                    there.map(|there| there.description.as_deref().and_then(|text| text.strip_prefix(COPIES_OF)));
                let own = match whose {
                    Some(Some(whose)) => key(whose) == key(layer),
                    Some(None) => is_plain(layer) && *name == usual(layer),
                    None => true,
                };
                own && !names.values().any(|taken| key(taken) == key(name))
            };
            let more = (2..).map(|number| format!("{}_{number}", usual(layer)));
            let name = std::iter::once(usual(layer)).chain(more).find(is_free).unwrap_or_default();
            names.insert(key(layer), name);
        }
        Self(names)
    }

    fn of(&self, layer: &str) -> &str {
        self.0.get(&key(layer)).map_or("", String::as_str)
    }
}

fn takes_part(object: &Object, settings: &Settings) -> bool {
    let role = settings.roles.get(&object.layer);
    object.selected && !read::is_own_layer(&object.layer) && role != Some(&Role::LeaveOut)
}

/// The layers for the copies, if these can go there and be seen: one of an earlier nest can be locked, off or frozen.
pub fn free_layers(objects: &[Object], settings: &Settings, layers: &[LayerDef]) -> Result<Names, String> {
    let used: BTreeSet<&str> =
        objects.iter().filter(|object| takes_part(object, settings)).map(|object| object.layer.as_str()).collect();
    let names = Names::new(used.iter().copied(), layers);
    if let Some(long) = used.iter().find(|layer| names.of(layer).chars().count() > LONGEST) {
        return Err(format!("The name of layer {long} is too long for a copy of it. Give it a shorter one."));
    }
    let own: BTreeSet<String> = names.0.values().map(|name| key(name)).chain([SHEET_LAYER.to_owned()]).collect();
    let ways = |layer: &LayerDef| {
        let ways = [
            (layer.locked, "locked", "Unlock it"),
            (layer.off, "off", "Turn it on"),
            (layer.frozen, "frozen", "Thaw it"),
        ];
        ways.into_iter().find(|(is, ..)| *is == Some(true)).map(|(_, is, way)| (is, way))
    };
    let shut = layers.iter().filter(|layer| own.contains(&key(&layer.name)));
    let shut: Vec<String> =
        shut.filter_map(|layer| ways(layer).map(|(is, way)| format!("Layer {} is {is}. {way}.", layer.name))).collect();
    if shut.is_empty() {
        return Ok(names);
    }
    Err(format!("The copies go on layers of their own, from an earlier nest. {}", shut.join(" ")))
}

/// Finds the selected objects that the program would not make a copy of, before the search instead of after it.
/// nest then says whether they matter. Gives the program's reasons.
pub fn mark_refused(
    host: &mut dyn HostApi,
    originals: &[DrawingObject],
    objects: &mut [Object],
    settings: &Settings,
) -> Result<Vec<String>, String> {
    let copied: Vec<usize> = (0..objects.len())
        .filter(|i| takes_part(&objects[*i], settings) && !matches!(objects[*i].geometry, Geometry::Unsupported { .. }))
        .collect();
    let layer = DrawingChange::Layer(LayerDef { name: SHEET_LAYER.into(), ..LayerDef::default() });
    let copies = copied.iter().map(|i| {
        let layer = Some(SHEET_LAYER.into());
        DrawingChange::Create(DrawingObject { handle: None, layer, ..originals[*i].clone() })
    });
    let changes: Vec<DrawingChange> = std::iter::once(layer).chain(copies).collect();
    let mut reasons = Vec::new();
    for refused in write::would_refuse(host, &changes)? {
        let Some(index) = refused.index.checked_sub(1).map(|index| copied[index]) else {
            return Err(refused.message);
        };
        let object = &mut objects[index];
        let kind = originals[index].shape.as_ref().map_or("object", Shape::kind);
        // An empty text shows nothing, so nothing is missing without it.
        let empty = matches!(&object.geometry, Geometry::Text { value, .. } if value.is_empty());
        let what = if empty { "empty text".to_owned() } else { format!("damaged {kind}") };
        if !empty {
            reasons.push(format!("The {kind} {} can't be copied: {}.", object.handle, refused.message));
        }
        object.geometry = Geometry::Unsupported { what, bounds: read::bounds(&object.geometry), blocks_nest: !empty };
    }
    Ok(reasons)
}

pub struct Placing {
    pub changes: Vec<DrawingChange>,
    /// Where the sheets' edges begin among the changes, and where the objects.
    first_sheet: usize,
    first_object: usize,
    /// Of each written object its copy and its original.
    written: Vec<(usize, String)>,
}

/// The whole layout with its first sheet's lower left corner at `origin`.
pub fn placing(
    layout: &Layout,
    settings: &Settings,
    originals: &[DrawingObject],
    layers: &[LayerDef],
    names: &Names,
    origin: [f64; 2],
) -> Result<Placing, String> {
    let by_handle: BTreeMap<&str, &DrawingObject> =
        originals.iter().filter_map(|object| Some((object.handle.as_deref()?, object))).collect();
    let mut objects = Vec::new();
    let mut written = Vec::new();
    let mut used = BTreeSet::new();
    for (index, copy) in layout.copies.iter().enumerate() {
        let shift = [origin[0] + copy.shift[0], origin[1] + copy.shift[1]];
        for handle in &copy.members {
            let lost = || format!("object {handle} can't be copied");
            let original = by_handle.get(handle.as_str()).ok_or_else(lost)?;
            let moved = nest::transform(&read::geometry(original), copy.turn_deg, shift).ok_or_else(lost)?;
            let shape = original.shape.as_ref().and_then(|shape| read::with_geometry(shape, &moved));
            let layer = original.layer.as_deref().unwrap_or("0");
            used.insert(layer);
            let new = DrawingObject {
                handle: None,
                space: Some("Model".into()),
                layer: Some(names.of(layer).to_owned()),
                shape,
                ..(*original).clone()
            };
            // What is written has to be what the layout was checked with.
            if read::geometry(&new) != moved {
                return Err(lost());
            }
            objects.push(DrawingChange::Create(new));
            written.push((index, handle.clone()));
        }
    }

    // A layer that is there already, from an earlier nest, stays as the person has it.
    let find = |name: &str| layers.iter().find(|layer| key(&layer.name) == key(name));
    let sheet = LayerDef { name: SHEET_LAYER.into(), color: Some(ObjectColor::Index(8)), ..LayerDef::default() };
    let copied = used.into_iter().map(|layer| {
        let own = find(layer);
        LayerDef {
            name: names.of(layer).to_owned(),
            description: Some(format!("{COPIES_OF}{layer}")),
            color: own.and_then(|own| own.color),
            linetype: own.and_then(|own| own.linetype.clone()),
            lineweight: own.and_then(|own| own.lineweight),
            ..LayerDef::default()
        }
    });
    let new = std::iter::once(sheet).chain(copied).filter(|layer| find(&layer.name).is_none());
    let mut changes: Vec<DrawingChange> = new.map(DrawingChange::Layer).collect();
    let first_sheet = changes.len();
    let [width, height] = settings.sheet;
    for sheet in 0..layout.sheets {
        let [x, y] = [origin[0] + sheet as f64 * layout.sheet_step, origin[1]];
        let corners = [[x, y], [x + width, y], [x + width, y + height], [x, y + height]];
        changes.push(DrawingChange::Create(DrawingObject {
            space: Some("Model".into()),
            layer: Some(SHEET_LAYER.into()),
            shape: Some(Shape::Polyline {
                vertices: corners.map(|[x, y]| [x, y, 0.0, 0.0, 0.0]).to_vec(),
                closed: true,
                elevation: 0.0,
                normal: [0.0, 0.0, 1.0],
            }),
            ..DrawingObject::default()
        }));
    }
    let first_object = changes.len();
    changes.extend(objects);
    Ok(Placing { changes, first_sheet, first_object, written })
}

impl Placing {
    /// The original of what change `index` makes.
    pub fn original(&self, index: usize) -> Option<String> {
        let (_, original) = self.written.get(index.checked_sub(self.first_object)?)?;
        Some(original.clone())
    }

    /// The first sheet's edge among the handles of what was written.
    pub fn sheet<'a>(&self, handles: &'a [Option<String>]) -> Option<&'a String> {
        handles.get(self.first_sheet)?.as_ref()
    }

    /// What was placed, as JSON: every copy with its turn and its shift in the drawing, every object with its original.
    pub fn trace(&self, layout: &Layout, run: &Run, origin: [f64; 2], handles: &[Option<String>]) -> Value {
        let settings = &run.settings;
        let missing = |part| settings.copies as usize - layout.copies.iter().filter(|copy| copy.part == part).count();
        // nest has one notice for each of these parts, in the same order.
        let missing = (0..run.parts).map(|part| (part, missing(part))).filter(|(_, count)| *count > 0);
        let missing = missing.zip(&layout.unplaced).map(|((part, count), notice)| {
            json!({ "part": part, "count": count, "members": notice.handles, "reason": notice.text })
        });
        let left_out = run
            .notes
            .iter()
            .flat_map(|notice| notice.handles.iter().map(|handle| json!({ "handle": handle, "reason": notice.text })));
        let copies = layout.copies.iter().map(|copy| {
            json!({
                "part": copy.part,
                "number": copy.number,
                "sheet": copy.sheet,
                "turn_deg": copy.turn_deg,
                "shift": [origin[0] + copy.shift[0], origin[1] + copy.shift[1]],
                "members": copy.members,
            })
        });
        let (sheets, objects) = handles[self.first_sheet..].split_at(layout.sheets);
        let objects = self
            .written
            .iter()
            .zip(objects)
            .map(|((copy, original), new)| json!({ "copy": copy, "original": original, "new": new }));
        json!({
            "origin": origin,
            "sheet": settings.sheet,
            "sheet_step": layout.sheet_step,
            "sheets": sheets,
            "gap": settings.gap,
            "margin": settings.margin,
            "unit_mm": settings.unit_mm,
            "asked": layout.asked,
            "missing": missing.collect::<Vec<_>>(),
            "understood": run.understood,
            "warnings": run.warnings,
            "left_out": left_out.collect::<Vec<_>>(),
            "copies": copies.collect::<Vec<_>>(),
            "objects": objects.collect::<Vec<_>>(),
        })
    }
}

/// The right end of the shapes whose size is known, and the objects whose extent has to be asked for.
pub fn right_of(objects: &[DrawingObject]) -> (Option<f64>, Vec<&DrawingObject>) {
    let mut right: Option<f64> = None;
    let mut ask = Vec::new();
    for object in objects {
        match (read::geometry(object), &object.shape) {
            // Construction lines have no end.
            (_, Some(Shape::Other { type_name })) if ["XLINE", "RAY"].contains(&type_name.as_str()) => {}
            (Geometry::Text { .. } | Geometry::Unsupported { .. }, _) => ask.push(object),
            (known, _) => {
                let end = read::bounds(&known).map(|bounds| bounds[2]);
                right = right.into_iter().chain(end).reduce(f64::max);
            }
        }
    }
    (right, ask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest::{Copy, Turning};

    const UP: [f64; 3] = [0.0, 0.0, 1.0];

    fn object(handle: &str, layer: &str, shape: Shape) -> DrawingObject {
        DrawingObject {
            handle: Some(handle.into()),
            space: Some("Model".into()),
            layer: Some(layer.into()),
            color: Some(ObjectColor::Index(4)),
            shape: Some(shape),
            ..DrawingObject::default()
        }
    }

    fn circle(x: f64) -> Shape {
        Shape::Circle { center: [x, 0.0, 0.0], radius: 5.0, normal: UP }
    }

    fn settings() -> Settings {
        Settings {
            sheet: [100.0, 50.0],
            gap: 1.0,
            margin: 1.0,
            turning: Turning::Any,
            copies: 2,
            seconds: 10.0,
            unit_mm: 1.0,
            roles: [("CUT".into(), Role::Cut), ("NOTES".into(), Role::LeaveOut)].into(),
        }
    }

    #[test]
    fn a_layout_is_written_with_its_sheets_layers_and_handles() {
        let originals = [
            object("A1", "CUT", circle(0.0)),
            object("A2", "xref|MARK", Shape::Line { start: [0.0; 3], end: [3.0, 0.0, 0.0] }),
        ];
        let layers = [LayerDef { name: "Cut".into(), color: Some(ObjectColor::Index(1)), ..LayerDef::default() }];
        let copy = |number, sheet, shift| Copy {
            part: 0,
            number,
            sheet,
            turn_deg: 90.0,
            shift,
            members: vec!["A1".into(), "A2".into()],
        };
        let layout = Layout {
            sheets: 2,
            sheet_step: 110.0,
            copies: vec![copy(1, 0, [10.0, 10.0]), copy(2, 1, [120.0, 10.0])],
            unplaced: Vec::new(),
            asked: 2,
        };
        let names = |layers: &[LayerDef]| Names::new(["CUT", "xref|MARK"].into_iter(), layers);
        let placing = placing(&layout, &settings(), &originals, &layers, &names(&layers), [1000.0, 7.0]).unwrap();
        let layer = |change: &DrawingChange| match change {
            DrawingChange::Layer(layer) => (layer.name.clone(), layer.color),
            _ => panic!("no layer"),
        };
        assert_eq!(layer(&placing.changes[1]), ("NEST_CUT".into(), Some(ObjectColor::Index(1))));
        assert_eq!(layer(&placing.changes[2]), ("NEST_xref_MARK".into(), None));
        assert_eq!(placing.changes.len(), 3 + 2 + 4);
        let DrawingChange::Create(sheet) = &placing.changes[4] else { panic!("no sheet") };
        let Some(Shape::Polyline { vertices, closed: true, .. }) = &sheet.shape else { panic!("no edge") };
        assert_eq!((vertices[0][..2].to_vec(), vertices[2][..2].to_vec()), (vec![1110.0, 7.0], vec![1210.0, 57.0]));
        let DrawingChange::Create(line) = &placing.changes[8] else { panic!("no line") };
        assert_eq!((line.handle.as_ref(), line.layer.as_deref()), (None, Some("NEST_xref_MARK")));
        assert_eq!(line.color, Some(ObjectColor::Index(4)));
        let Some(Shape::Line { start, end }) = line.shape else { panic!("no line") };
        assert_eq!(start, [1120.0, 17.0, 0.0]);
        assert!((end[0] - 1120.0).abs() < 1e-9 && (end[1] - 20.0).abs() < 1e-9);

        let handles: Vec<_> = (0..9).map(|n| (n > 2).then(|| format!("B{n}"))).collect();
        assert_eq!(placing.sheet(&handles).unwrap(), "B3");
        assert_eq!(placing.written[3], (1, "A2".to_owned()));
        let there = [LayerDef { name: "nest_sheet".into(), ..LayerDef::default() }, layers[0].clone()];
        let again = super::placing(&layout, &settings(), &originals, &there, &names(&there), [0.0; 2]).unwrap();
        assert_eq!(layer(&again.changes[0]).0, "NEST_CUT", "a layer that is there is left alone");
        let gone = Layout { copies: vec![Copy { members: vec!["A9".into()], ..copy(1, 0, [0.0; 2]) }], ..layout };
        assert!(super::placing(&gone, &settings(), &originals, &layers, &names(&layers), [0.0; 2]).is_err());
    }

    #[test]
    fn every_layer_has_a_layer_of_its_own_on_the_sheets() {
        let names = |used: &[&str], there: &[(&str, &str)]| {
            let layer = |(name, text): &(&str, &str)| LayerDef {
                name: (*name).into(),
                description: Some((*text).into()),
                ..LayerDef::default()
            };
            let names = Names::new(used.iter().copied(), &Vec::from_iter(there.iter().map(layer)));
            used.iter().map(|layer| names.of(layer).to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(names(&["Sheet", "SHEET_LAYER"], &[]), ["NEST_Sheet_LAYER_2", "NEST_SHEET_LAYER"]);
        assert_eq!(names(&["xref|CUT", "XREF_cut", "Cut", "CUT"], &[])[..2], ["NEST_xref_CUT_2", "NEST_XREF_cut"]);
        assert_eq!(names(&["Cut", "CUT"], &[]), ["NEST_Cut"; 2], "one layer, spelled in two ways");
        assert_eq!(names(&["ölçü", "ÖLÇÜ"], &[]), ["NEST_ölçü"; 2]);
        // The program keeps these apart.
        for pair in [["MASS", "Maß"], ["YAZI", "YAZı"], ["FIN", "ﬁn"], ["K", "\u{212a}"]] {
            assert_eq!(names(&pair, &[]), pair.map(|layer| format!("NEST_{layer}")));
        }
        assert_eq!(names(&["PART ", "PART", "SHEET "], &[]), ["NEST_PART_2", "NEST_PART", "NEST_SHEET_LAYER"]);
        assert_eq!(names(&["PART "], &[("NEST_PART", "Copies of PART")]), ["NEST_PART_2"]);
        assert_eq!(names(&["Maß"], &[("NEST_MASS", "Copies of MASS")]), ["NEST_Maß"]);
        // One that is there is the same layer's again, or it is another's.
        let there =
            [("nest_xref_cut", "Copies of XREF|cut"), ("NEST_CUT", ""), ("NEST_SHEET_LAYER", "Copies of Sheet")];
        assert_eq!(names(&["xref|CUT", "CUT", "Sheet"], &there), ["NEST_xref_CUT", "NEST_CUT", "NEST_Sheet_LAYER"]);
        assert_eq!(names(&["xref_CUT", "SHEET_LAYER"], &there), ["NEST_xref_CUT_2", "NEST_SHEET_LAYER_2"]);
        assert_eq!(names(&["a|B"], &[("NEST_a_B", "")]), ["NEST_a_B_2"], "nobody knows whose it is");
    }

    #[test]
    fn a_change_of_a_nested_object_is_seen_and_no_other() {
        let before = [
            object("A1", "CUT", circle(0.0)),
            object("A2", "NOTES", circle(20.0)),
            object("A3", "CUT", circle(40.0)),
            object("A4", "NEST_CUT", circle(60.0)),
        ];
        let objects: Vec<Object> = before
            .iter()
            .map(|object| Object {
                handle: object.handle.clone().unwrap(),
                layer: object.layer.clone().unwrap(),
                selected: object.handle.as_deref() != Some("A3"),
                geometry: read::geometry(object),
                extent: None,
            })
            .collect();
        let look = |now: &[DrawingObject]| changed(&objects, &settings(), &before, now);
        assert!(look(&before).is_empty());
        assert!(look(&before[..3]).is_empty(), "our own sheets may come and go");
        let mut now = before.clone();
        now[1].shape = Some(circle(21.0));
        assert!(look(&now).is_empty(), "a layer that was left out");
        assert!(look(&before[..2]).is_empty(), "not selected");
        now[0].shape = Some(circle(1e-6));
        assert_eq!(look(&now), ["A1"]);
        now[0] = DrawingObject { color: Some(ObjectColor::Index(5)), ..before[0].clone() };
        assert_eq!(look(&now), ["A1"], "its copy would have the old colour");
        assert_eq!(look(&[]), ["A1"]);
    }

    #[test]
    fn texts_and_blocks_have_to_be_asked_for_and_construction_lines_have_no_end() {
        let other = |name: &str| Shape::Other { type_name: name.into() };
        let objects = [
            object("A1", "0", circle(70.0)),
            object("A2", "0", other("XLINE")),
            object("A3", "0", other("ACAD_TABLE")),
        ];
        let (right, ask) = right_of(&objects);
        assert_eq!((right, ask.len()), (Some(75.0), 1));
    }
}
