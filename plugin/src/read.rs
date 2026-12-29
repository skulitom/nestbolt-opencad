//! The drawing's objects, read through `drawing.read@1` and put in nest's terms.
use std::time::{Duration, Instant};

use nest::{Geometry, Object};
use ocs_plugin_api::drawing::{
    DrawingObject, DrawingPage, DrawingQuery, LayerDef, OP_DRAWING_LAYERS, OP_DRAWING_READ, Shape,
};
use ocs_plugin_api::host::HostApi;
use ocs_plugin_api::ops::{
    MAX_OP_ITEMS, OpItem, OpItemOutcome, OpRequest, READ_GRANT_MAX_BYTES, READ_GRANT_MAX_ROWS, ReadGrant,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::extent;

/// Everything this plugin writes stands on a layer that begins with this.
pub const OWN_LAYERS: &str = "NEST_";
/// The program ends a plugin whose command takes 30 s.
const READ_SECONDS: u64 = 20;
/// A read grant is good for 64 MiB of answers and lasts as long as the plugin asks for, and while it lasts there is no
/// other. The interface's own helper asks for an hour, in which a few looks at a large drawing use it up.
const GRANT: Duration = Duration::from_millis(1000);
/// Heights that differ by less count as level.
const LEVEL: f64 = 1e-6;
const UP: [f64; 3] = [0.0, 0.0, 1.0];
const DOWN: [f64; 3] = [0.0, 0.0, -1.0];

/// `[min x, min y, max x, max y]`.
pub type Bounds = [f64; 4];

pub fn is_own_layer(layer: &str) -> bool {
    layer.get(..OWN_LAYERS.len()).is_some_and(|start| start.eq_ignore_ascii_case(OWN_LAYERS))
}

/// One reading of the drawing: the program's read grant, and how long it may take.
pub struct Reader<'h> {
    host: &'h mut dyn HostApi,
    grant: Option<(ReadGrant, Instant)>,
    started: Instant,
}

impl<'h> Reader<'h> {
    pub fn new(host: &'h mut dyn HostApi) -> Self {
        Self { host, grant: None, started: Instant::now() }
    }

    fn in_time(&self) -> Result<(), String> {
        match self.started.elapsed().as_secs() {
            0..READ_SECONDS => Ok(()),
            _ => Err(format!("this drawing takes more than {READ_SECONDS} s to read")),
        }
    }

    /// Every object of model space, in the order of the handles.
    pub fn model_space(&mut self) -> Result<Vec<DrawingObject>, String> {
        self.all(None)
    }

    /// Those of these objects that are in model space.
    pub fn named(&mut self, handles: &[String]) -> Result<Vec<DrawingObject>, String> {
        // A question holds 64 KiB.
        let some = handles.chunks(2000).map(|some| self.all(Some(some.to_vec())));
        Ok(some.collect::<Result<Vec<_>, _>>()?.concat())
    }

    fn all(&mut self, handles: Option<Vec<String>>) -> Result<Vec<DrawingObject>, String> {
        const CHANGED: &str = "the drawing changed while it was read";
        let mut query = DrawingQuery { space: Some("Model".into()), handles, ..DrawingQuery::default() };
        let mut objects = Vec::new();
        let mut revision = None;
        loop {
            let page: DrawingPage = self.one(OP_DRAWING_READ, &query)?;
            if *revision.get_or_insert(page.rev) != page.rev {
                return Err(CHANGED.into());
            }
            for mut object in page.objects {
                // A long polyline comes in pieces. Of other long shapes the first piece will do: nobody nests them.
                while let (Some(total), Some(Shape::Polyline { vertices, .. })) =
                    (object.points_total, &mut object.shape)
                    && vertices.len() < total as usize
                {
                    let rest = DrawingQuery {
                        handles: Some(object.handle.iter().cloned().collect()),
                        points_from: Some(vertices.len() as u32),
                        ..DrawingQuery::default()
                    };
                    let rest: DrawingPage = self.one(OP_DRAWING_READ, &rest)?;
                    match rest.objects.into_iter().next().and_then(|object| object.shape) {
                        Some(Shape::Polyline { vertices: more, .. }) if !more.is_empty() => vertices.extend(more),
                        _ => return Err(CHANGED.into()),
                    }
                }
                object.points_total = None;
                objects.push(object);
            }
            if page.next.is_none() {
                return Ok(objects);
            }
            query.after = page.next;
            self.in_time()?;
        }
    }

    pub fn layers(&mut self) -> Result<Vec<LayerDef>, String> {
        let mut layers: Vec<LayerDef> = Vec::new();
        let mut after = Value::Null;
        loop {
            let mut page: Value = self.one(OP_DRAWING_LAYERS, &json!({ "after": after }))?;
            layers.extend(serde_json::from_value::<Vec<_>>(page["layers"].take()).map_err(|e| e.to_string())?);
            after = page["next"].take();
            if after.is_null() {
                return Ok(layers);
            }
        }
    }

    fn one<A: DeserializeOwned>(&mut self, op: &str, question: &impl Serialize) -> Result<A, String> {
        self.op(op, std::slice::from_ref(question))?.pop().ok_or_else(|| "the program gave no answer".into())
    }

    /// Asks the program, and gives an answer for each question.
    fn op<A: DeserializeOwned>(&mut self, op: &str, questions: &[impl Serialize]) -> Result<Vec<A>, String> {
        let text = |question| serde_json::to_string(question).map_err(|e| e.to_string());
        let items = questions.iter().map(text).enumerate();
        let items = items.map(|(item, args_json)| Ok(OpItem { item_id: item as u32, args_json: args_json? }));
        let mut request = OpRequest::new(1, op, 0, String::new());
        request.items = items.collect::<Result<_, String>>()?;
        let mut refusal = "the program gave no answer".to_owned();
        for _ in 0..3 {
            let (grant, since) = match self.grant.take() {
                Some(grant) => grant,
                None => {
                    let ask =
                        ReadGrant::request(1, READ_GRANT_MAX_ROWS, READ_GRANT_MAX_BYTES, GRANT.as_millis() as u64);
                    let answer = self.host.op_invoke(&ask?)?;
                    (ReadGrant::from_answer(&answer).map_err(|refusal| refusal.text())?, Instant::now())
                }
            };
            let mut named = request.clone();
            grant.stamp(&mut named);
            let answer = self.host.op_invoke(&named)?;
            let Some(refused) = answer.first_refusal() else {
                self.grant = Some((grant, since));
                let answers = answer.results.iter().filter_map(|result| match &result.outcome {
                    OpItemOutcome::Applied { summary_json } => Some(serde_json::from_str(summary_json)),
                    _ => None,
                });
                let answers = answers.collect::<Result<Vec<A>, _>>().map_err(|e| e.to_string())?;
                let whole = answers.len() == questions.len();
                return if whole { Ok(answers) } else { Err("the program answered in part".into()) };
            };
            refusal = refused.text();
            if refused.code == "ReadBudgetExhausted" {
                std::thread::sleep(GRANT.saturating_sub(since.elapsed()) + Duration::from_millis(20));
            } else if !ReadGrant::refused(&answer) {
                break;
            }
        }
        Err(refusal)
    }

    /// Answers whether objects meet boxes, for `extent`.
    fn ask<'r>(&'r mut self, objects: &'r [&DrawingObject]) -> impl extent::Ask + use<'r, 'h> {
        // Each answer repeats its object, and all of one request together have to stay under 1 MiB.
        let size = |o: &&DrawingObject| serde_json::to_string(o).map_or(0, |text| text.len().min(64 * 1024));
        let largest = objects.iter().map(size).max().unwrap_or(0);
        let at_once = (900_000 / (largest + 500)).clamp(1, MAX_OP_ITEMS);
        move |asked: &[(usize, Bounds)]| self.meets(objects, asked, at_once)
    }

    fn meets(
        &mut self,
        objects: &[&DrawingObject],
        asked: &[(usize, Bounds)],
        at_once: usize,
    ) -> Result<Vec<bool>, String> {
        let mut met = Vec::with_capacity(asked.len());
        for some in asked.chunks(at_once) {
            self.in_time()?;
            let questions = some.iter().map(|(index, bounds)| DrawingQuery {
                handles: Some(objects[*index].handle.iter().cloned().collect()),
                bounds: Some(*bounds),
                ..DrawingQuery::default()
            });
            let pages: Vec<DrawingPage> = self.op(OP_DRAWING_READ, &Vec::from_iter(questions))?;
            met.extend(pages.iter().map(|page| !page.objects.is_empty()));
        }
        Ok(met)
    }

    /// An x to the right of all `objects` and of `from`.
    pub fn right_end(&mut self, objects: &[&DrawingObject], from: f64, step: f64) -> Result<f64, String> {
        extent::right_end(objects.len(), from, step, self.ask(objects))
    }
}

/// The drawing's objects as nest takes them. The extents of blocks and other kinds without a shape are asked for
/// within the selected shapes' own extent: outside it nothing can lie in a part.
pub fn objects(reader: &mut Reader, all: &[DrawingObject], selected: &[String]) -> Result<Vec<Object>, String> {
    let selected: std::collections::BTreeSet<&str> = selected.iter().map(String::as_str).collect();
    let is_selected = |o: &DrawingObject| o.handle.as_deref().is_some_and(|handle| selected.contains(handle));
    let mut objects: Vec<Object> = all.iter().map(|o| as_object(o, is_selected(o))).collect();
    let area = area(&objects);
    // Of the texts the selected ones, and those that reach into the selection.
    let lines = (0..all.len()).filter_map(|i| Some((i, line_of(all[i].shape.as_ref()?)?)));
    let (mut texts, others): (Vec<_>, Vec<_>) = lines.partition(|(i, _)| objects[*i].selected);
    if let Some(area) = area {
        let asked: Vec<&DrawingObject> = others.iter().map(|(i, _)| &all[*i]).collect();
        let near = reader.ask(&asked)(&Vec::from_iter((0..asked.len()).map(|index| (index, area))))?;
        texts.extend(others.into_iter().zip(near).filter(|(_, near)| *near).map(|(text, _)| text));
    }
    let asked: Vec<&DrawingObject> = texts.iter().map(|(i, _)| &all[*i]).collect();
    let around: Vec<Bounds> = texts.iter().map(|(_, line)| line.around()).collect();
    let drawn = extent::within(&around, 12, reader.ask(&asked))?;
    for ((index, line), drawn) in texts.iter().zip(drawn) {
        let object = &mut objects[*index];
        object.extent = drawn;
        if let Some(what) = drawn.and_then(|drawn| line.turned_over(drawn)).filter(|_| object.selected) {
            object.geometry = Geometry::Unsupported { what: what.to_owned(), bounds: drawn, blocks_nest: true };
        }
    }
    let Some(area) = area else { return Ok(objects) };
    let unknown: Vec<usize> = (0..objects.len())
        .filter(|i| matches!(objects[*i].geometry, Geometry::Unsupported { blocks_nest: true, .. }))
        .collect();
    let asked: Vec<&DrawingObject> = unknown.iter().map(|i| &all[*i]).collect();
    let found = extent::within(&vec![area; asked.len()], 16, reader.ask(&asked))?;
    let nowhere = extent::only_origin(asked.len(), reader.ask(&asked))?;
    for ((index, found), nowhere) in unknown.into_iter().zip(found).zip(nowhere) {
        if let Geometry::Unsupported { what, bounds, blocks_nest } = &mut objects[index].geometry {
            // Without an extent nobody can say where it lies, so it stops the nest. A drawn point can be at the origin.
            let nowhere = nowhere && what != "point";
            (*bounds, *blocks_nest) = (found.filter(|_| !nowhere), nowhere || found.is_some());
        }
    }
    Ok(objects)
}

/// The side of its point that a text's letters lie on, for one that has a side. The program's interface does not say
/// that a text is written backwards or upside down, and a copy would not be.
fn line_of(shape: &Shape) -> Option<extent::Line> {
    let (at, value, height, width, turn, anchor) = match shape {
        Shape::Text { at, value, height, width_factor, rotation_deg, anchor, .. } => {
            (at, value, height, *width_factor, rotation_deg, anchor)
        }
        Shape::Mtext { at, value, height, rotation_deg, anchor, .. } => (at, value, height, 1.0, rotation_deg, anchor),
        _ => return None,
    };
    // One between two points, or anchored in the middle of its letters, has no side to be wrong on.
    let (row, column) = anchor.split_once('_').unwrap_or_default();
    let between = match shape {
        Shape::Text { to: Some(to), .. } => (to[0] - at[0]).hypot(to[1] - at[1]),
        _ => 0.0,
    };
    Some(extent::Line {
        at: flat(*at),
        turn_deg: *turn,
        height: *height,
        length: (value.chars().count() as f64 * height * width.abs().max(1.0)).max(between),
        along: match column {
            "left" => 1.0,
            "right" => -1.0,
            _ => 0.0,
        },
        up: match row {
            "baseline" | "bottom" => 1.0,
            "top" => -1.0,
            _ => 0.0,
        },
    })
    .filter(|line| !value.trim().is_empty() && line.height > 0.0)
}

/// An object as nest takes it, the extent of one without a shape still unknown.
pub fn as_object(object: &DrawingObject, selected: bool) -> Object {
    Object {
        handle: object.handle.clone().unwrap_or_default(),
        layer: object.layer.clone().unwrap_or_else(|| "0".into()),
        selected,
        geometry: geometry(object),
        extent: None,
    }
}

/// The extent of the selected shapes.
pub fn area(objects: &[Object]) -> Option<Bounds> {
    objects.iter().filter(|o| o.selected && !is_own_layer(&o.layer)).filter_map(|o| bounds(&o.geometry)).reduce(join)
}

pub fn join(a: Bounds, b: Bounds) -> Bounds {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

pub fn overlap(a: Bounds, b: Bounds) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// A box that holds the shape, sometimes a little large; of a text its anchor alone.
pub fn bounds(geometry: &Geometry) -> Option<Bounds> {
    let about = |[x, y]: [f64; 2], r: f64| [x - r, y - r, x + r, y + r];
    match geometry {
        Geometry::Line { start, end } => Some(join(about(*start, 0.0), about(*end, 0.0))),
        Geometry::Arc { center, radius, .. } | Geometry::Circle { center, radius } => Some(about(*center, *radius)),
        Geometry::Ellipse { center, major, ratio, .. } => {
            Some(about(*center, major[0].hypot(major[1]) * ratio.abs().max(1.0)))
        }
        Geometry::Polyline { vertices, closed } => {
            let next = |i: usize| vertices.get(i + 1).or(vertices.first().filter(|_| *closed));
            let piece = |(i, v): (usize, &[f64; 5])| {
                let point = about([v[0], v[1]], 0.0);
                let Some(end) = next(i).filter(|_| v[2] != 0.0) else { return point };
                // The arc's height over its chord is half the chord times the bulge.
                let chord = (end[0] - v[0]).hypot(end[1] - v[1]);
                let middle = [(v[0] + end[0]) / 2.0, (v[1] + end[1]) / 2.0];
                join(point, about(middle, chord / 2.0 * v[2].abs().max(1.0)))
            };
            vertices.iter().enumerate().map(piece).reduce(join)
        }
        Geometry::Spline { control_points, .. } => control_points.iter().map(|p| about(*p, 0.0)).reduce(join),
        Geometry::Text { at, .. } => Some(about(*at, 0.0)),
        Geometry::Unsupported { bounds, .. } => *bounds,
    }
}

fn level(heights: impl IntoIterator<Item = f64>) -> bool {
    let (low, high) = heights.into_iter().fold((f64::MAX, f64::MIN), |(low, high), z| (low.min(z), high.max(z)));
    high - low <= LEVEL
}

fn flat([x, y, _]: [f64; 3]) -> [f64; 2] {
    [x, y]
}

/// The object's shape, or what it is that can't be nested, in words that take an `s` for several.
pub fn geometry(object: &DrawingObject) -> Geometry {
    let no = |what: String| Geometry::Unsupported { what, bounds: None, blocks_nest: true };
    let turned =
        |kind: &str, normal: [f64; 3]| no(format!("{} {kind}", if normal == DOWN { "mirrored" } else { "tilted" }));
    let Some(shape) = &object.shape else { return no("shapeless object".into()) };
    match shape {
        Shape::Line { start, end } if level([start[2], end[2]]) => {
            Geometry::Line { start: flat(*start), end: flat(*end) }
        }
        Shape::Line { .. } => no("tilted line".into()),
        Shape::Circle { normal, .. } if *normal != UP => turned("circle", *normal),
        Shape::Circle { center, radius, .. } => Geometry::Circle { center: flat(*center), radius: *radius },
        Shape::Arc { normal, .. } if *normal != UP => turned("arc", *normal),
        Shape::Arc { center, radius, start_deg, end_deg, .. } => {
            Geometry::Arc { center: flat(*center), radius: *radius, start_deg: *start_deg, end_deg: *end_deg }
        }
        Shape::Ellipse { normal, .. } if *normal != UP => turned("ellipse", *normal),
        Shape::Ellipse { major, .. } if !level([0.0, major[2]]) => turned("ellipse", UP),
        Shape::Ellipse { center, major, ratio, start_deg, end_deg, .. } => Geometry::Ellipse {
            center: flat(*center),
            major: flat(*major),
            ratio: *ratio,
            start_deg: *start_deg,
            end_deg: *end_deg,
        },
        Shape::Polyline { normal, .. } if *normal != UP => turned("polyline", *normal),
        Shape::Polyline { vertices, closed, .. } => Geometry::Polyline { vertices: vertices.clone(), closed: *closed },
        Shape::Spline { control_points, .. } if control_points.is_empty() => no("fit-point spline".into()),
        Shape::Spline { control_points, .. } if !level(control_points.iter().map(|p| p[2])) => {
            no("tilted spline".into())
        }
        Shape::Spline { degree, control_points, knots, weights, closed, .. } => Geometry::Spline {
            degree: *degree,
            control_points: control_points.iter().copied().map(flat).collect(),
            knots: knots.clone(),
            weights: weights.clone(),
            closed: *closed,
        },
        Shape::Text { normal, .. } if *normal != UP => turned("text", *normal),
        Shape::Text { at, to, height, rotation_deg, value, .. } => Geometry::Text {
            at: flat(*at),
            to: to.map(flat),
            height: *height,
            rotation_deg: *rotation_deg,
            value: value.clone(),
        },
        Shape::Mtext { at, height, rotation_deg, value, .. } => Geometry::Text {
            at: flat(*at),
            to: None,
            height: *height,
            rotation_deg: *rotation_deg,
            value: value.clone(),
        },
        Shape::BlockRef { .. } => no("block".into()),
        Shape::Polyline3D { .. } => no("3D polyline".into()),
        Shape::Face3d { .. } => no("3D face".into()),
        Shape::Other { type_name } => {
            let name = type_name.to_ascii_uppercase();
            let note = ["DIMENSION", "LEADER"].into_iter().find(|kind| name.contains(kind));
            match note {
                Some(kind) => {
                    Geometry::Unsupported { what: kind.to_ascii_lowercase(), bounds: None, blocks_nest: false }
                }
                None => no(format!("{name} object")),
            }
        }
        Shape::Hatch { .. } => no("hatch area".into()),
        other => no(other.kind().to_owned()),
    }
}

/// The original's shape with nest's turned and moved geometry in it: heights, widths and text styles stay its own.
pub fn with_geometry(original: &Shape, moved: &Geometry) -> Option<Shape> {
    fn to(point: &mut [f64; 3], [x, y]: [f64; 2]) {
        (point[0], point[1]) = (x, y);
    }
    let mut shape = original.clone();
    match (&mut shape, moved) {
        (Shape::Line { start, end }, Geometry::Line { start: a, end: b }) => {
            to(start, *a);
            to(end, *b);
        }
        (Shape::Circle { center, .. }, Geometry::Circle { center: c, .. }) => to(center, *c),
        (Shape::Arc { center, start_deg, end_deg, .. }, Geometry::Arc { center: c, start_deg: a, end_deg: b, .. }) => {
            to(center, *c);
            (*start_deg, *end_deg) = (*a, *b);
        }
        (Shape::Ellipse { center, major, .. }, Geometry::Ellipse { center: c, major: m, .. }) => {
            to(center, *c);
            to(major, *m);
        }
        (Shape::Polyline { vertices, .. }, Geometry::Polyline { vertices: v, .. }) => vertices.clone_from(v),
        (Shape::Spline { control_points, fit_points, .. }, Geometry::Spline { control_points: points, .. })
            if control_points.len() == points.len() =>
        {
            control_points.iter_mut().zip(points).for_each(|(point, moved)| to(point, *moved));
            // The control points say it all; fit points left where they were would contradict them.
            fit_points.clear();
        }
        (Shape::Text { at, to: end, rotation_deg, .. }, Geometry::Text { at: a, to: b, rotation_deg: r, .. }) => {
            to(at, *a);
            if let (Some(end), Some(b)) = (end, b) {
                to(end, *b);
            }
            *rotation_deg = *r;
        }
        (Shape::Mtext { at, rotation_deg, .. }, Geometry::Text { at: a, rotation_deg: r, .. }) => {
            to(at, *a);
            *rotation_deg = *r;
        }
        _ => return None,
    }
    Some(shape)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_1_SQRT_2;

    fn of(shape: Shape) -> DrawingObject {
        DrawingObject { shape: Some(shape), ..DrawingObject::default() }
    }

    fn stops(shape: Shape) -> Option<String> {
        match geometry(&of(shape)) {
            Geometry::Unsupported { what, blocks_nest: true, .. } => Some(what),
            _ => None,
        }
    }

    #[test]
    fn what_can_not_be_nested_says_why() {
        let line = |z| Shape::Line { start: [0.0, 0.0, 3.0], end: [1.0, 0.0, z] };
        assert_eq!(stops(line(4.0)).unwrap(), "tilted line");
        assert_eq!(stops(line(3.0 + 1e-9)), None);
        let circle = |normal| Shape::Circle { center: [0.0; 3], radius: 1.0, normal };
        assert_eq!(stops(circle(DOWN)).unwrap(), "mirrored circle");
        assert_eq!(stops(circle([0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2])).unwrap(), "tilted circle");
        assert_eq!(stops(circle(UP)), None);
        let other = |name: &str| Shape::Other { type_name: name.into() };
        assert_eq!(stops(other("REGION")).unwrap(), "REGION object");
        for name in ["DIMENSION", "DIMENSION_ALIGNED", "LEADER", "MULTILEADER"] {
            assert_eq!(stops(other(name)), None, "{name} is named and stops nothing");
        }
        let spline = |control_points: Vec<[f64; 3]>| Shape::Spline {
            degree: 3,
            control_points,
            knots: Vec::new(),
            weights: Vec::new(),
            fit_points: vec![[0.0; 3], [1.0, 1.0, 0.0]],
            closed: false,
        };
        assert_eq!(stops(spline(Vec::new())).unwrap(), "fit-point spline");
        assert_eq!(stops(spline(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]])).unwrap(), "tilted spline");
    }

    #[test]
    fn a_copy_differs_from_its_original_in_place_and_turn_alone() {
        let up = UP;
        let shapes = [
            Shape::Line { start: [1.0, 2.0, 7.0], end: [3.0, 4.0, 7.0] },
            Shape::Circle { center: [1.0, 2.0, 7.0], radius: 3.0, normal: up },
            Shape::Arc { center: [1.0, 2.0, 7.0], radius: 3.0, start_deg: 10.0, end_deg: 80.0, normal: up },
            Shape::Ellipse {
                center: [1.0, 2.0, 7.0],
                major: [3.0, 1.0, 0.0],
                ratio: 0.5,
                start_deg: 10.0,
                end_deg: 80.0,
                normal: up,
            },
            Shape::Polyline {
                vertices: vec![[0.0, 0.0, 1.0, 0.5, 0.6], [4.0, 0.0, 0.0, 0.0, 0.0]],
                closed: true,
                elevation: 7.0,
                normal: up,
            },
            Shape::Text {
                at: [1.0, 2.0, 7.0],
                value: "P1".into(),
                height: 8.0,
                rotation_deg: 10.0,
                style: "Bold".into(),
                anchor: "fit".into(),
                to: Some([9.0, 2.0, 7.0]),
                width_factor: 0.8,
                normal: up,
            },
            Shape::Mtext {
                at: [1.0, 2.0, 7.0],
                value: "P1".into(),
                height: 8.0,
                width: 40.0,
                rotation_deg: 10.0,
                style: "Bold".into(),
                anchor: "middle_center".into(),
                mask: None,
            },
        ];
        for shape in shapes {
            let original = geometry(&of(shape.clone()));
            let moved = nest::transform(&original, 90.0, [100.0, 0.0]).unwrap();
            let copy = with_geometry(&shape, &moved).unwrap();
            assert_ne!(copy, shape);
            assert_eq!(geometry(&of(copy.clone())), moved, "{}", shape.kind());
            // Put back where it was, it is the original again: nothing else has changed.
            assert_eq!(with_geometry(&copy, &original).unwrap(), shape);
        }
    }

    #[test]
    fn a_spline_goes_by_its_control_points() {
        let shape = Shape::Spline {
            degree: 1,
            control_points: vec![[0.0, 0.0, 2.0], [1.0, 0.0, 2.0]],
            knots: vec![0.0, 0.0, 1.0, 1.0],
            weights: vec![1.0, 2.0],
            fit_points: vec![[0.0, 0.0, 2.0], [1.0, 0.0, 2.0]],
            closed: false,
        };
        let moved = nest::transform(&geometry(&of(shape.clone())), 0.0, [5.0, 5.0]).unwrap();
        let Some(Shape::Spline { control_points, fit_points, knots, weights, .. }) = with_geometry(&shape, &moved)
        else {
            panic!("no spline")
        };
        assert_eq!(control_points, [[5.0, 5.0, 2.0], [6.0, 5.0, 2.0]]);
        assert_eq!((fit_points.len(), knots.len(), weights), (0, 4, vec![1.0, 2.0]));
    }

    #[test]
    fn boxes_hold_the_shapes() {
        let half_round = Geometry::Polyline {
            vertices: vec![[0.0, 0.0, 0.0, 0.0, 0.0], [10.0, 0.0, 1.0, 0.0, 0.0], [10.0, 4.0, 0.0, 0.0, 0.0]],
            closed: true,
        };
        let [x0, y0, x1, y1] = bounds(&half_round).unwrap();
        assert!(x0 <= 0.0 && y0 <= 0.0 && x1 >= 12.0 && y1 >= 4.0 && x1 < 13.0);
        assert!(is_own_layer("nest_Cut") && !is_own_layer("NESTING") && !is_own_layer("Ünest_"));
    }
}
