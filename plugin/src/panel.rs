//! The panel: what the person fills in, and its way to nest's settings and back.
use std::collections::{BTreeMap, BTreeSet};

use nest::{Geometry, Object, Proposal, Question, Role, Settings, Turning, shown};
use ocs_plugin_api::dialog::{ButtonStyle, DialogControl, DialogValue, PanelDef, PanelSnapshot, TextStyle};
use ocs_plugin_api::ribbon::IconKind;

use crate::read::{self, Bounds};

pub const ID: &str = "nestbolt";
pub const STATUS: &str = "status";
pub const SELECT: &str = "Select the objects of your parts, then press Nest.";
/// How many reasons for a refusal the panel shows at once: nest puts the one that helps most first, and each may be
/// three lines long there. The command line gets all of them.
pub const REASONS: usize = 1;
/// The same for what a person should know of a layout.
pub const WARNINGS: usize = 3;
pub const ICON: &[u8] = include_bytes!("nest.svg");

const SECONDS: [f64; 3] = [10.0, 30.0, 60.0];
const TURNING: [(&str, Turning); 3] =
    [("Any angle", Turning::Any), ("90 degrees", Turning::Quarter), ("None", Turning::None)];
/// A layer with something selected on it.
const ROLES: [(&str, Role); 3] = [("Cut", Role::Cut), ("Mark", Role::Mark), ("Leave out", Role::LeaveOut)];
/// A layer with nothing selected on it: with any role but `LeaveOut` its objects stop the nest inside a part.
const OTHERS: [(&str, Role); 2] = [("Stop if on a part", Role::Mark), ("Leave out", Role::LeaveOut)];
/// What stands there instead of a role that nobody can guess.
pub const CHOOSE: &str = "Choose...";

impl Row {
    fn options(&self) -> &'static [(&'static str, Role)] {
        if self.selected { &ROLES } else { &OTHERS }
    }
}

/// The drawing's unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unit {
    pub name: &'static str,
    pub mm: f64,
    /// Whether the drawing says so itself; if not, the panel asks.
    pub known: bool,
}

const UNNAMED: [(&str, Unit); 2] = [
    ("Millimetres", Unit { name: "mm", mm: 1.0, known: false }),
    ("Inches", Unit { name: "inches", mm: 25.4, known: false }),
];

impl Unit {
    /// From the drawing's INSUNITS; without it MEASUREMENT (0 is imperial) decides what the panel proposes.
    pub fn of(insunits: Option<f64>, measurement: Option<f64>) -> Self {
        let (name, mm) = match insunits.unwrap_or(0.0) as i64 {
            1 => ("inches", 25.4),
            2 => ("feet", 304.8),
            4 => ("mm", 1.0),
            5 => ("cm", 10.0),
            6 => ("m", 1000.0),
            8 => ("microinches", 25.4e-6),
            9 => ("mils", 0.0254),
            10 => ("yards", 914.4),
            13 => ("microns", 1e-3),
            14 => ("dm", 100.0),
            21 => ("US survey feet", 1_200_000.0 / 3937.0),
            _ => return UNNAMED[usize::from(measurement == Some(0.0))].1,
        };
        Self { name, mm, known: true }
    }
}

/// A layer the panel lists.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub layer: String,
    pub selected: bool,
}

/// The selection's layers, then the others that have something near it. An earlier nest is no part of a selection.
pub fn rows(objects: &[Object]) -> Vec<Row> {
    let area = read::area(objects);
    let near = |object: &Object| match (&object.geometry, read::bounds(&object.geometry), area) {
        (Geometry::Unsupported { blocks_nest, .. }, None, _) => *blocks_nest,
        (_, Some(bounds), Some(area)) => read::overlap(bounds, area),
        _ => false,
    };
    let mut listed: [BTreeSet<&str>; 2] = Default::default();
    for object in objects {
        if object.selected && !read::is_own_layer(&object.layer) {
            listed[0].insert(&object.layer);
        } else if near(object) {
            listed[1].insert(&object.layer);
        }
    }
    let [selected, others] = listed;
    let row = |layer: &&str, selected| Row { layer: (*layer).to_owned(), selected };
    selected.iter().map(|l| row(l, true)).chain(others.difference(&selected).map(|l| row(l, false))).collect()
}

/// A role that the person has given a layer, with the outlines on that layer that it was given for: those that went
/// round or lay inside something of another layer that was selected then.
#[derive(Debug, Clone, PartialEq)]
struct Answer {
    row: Row,
    role: Role,
    about: BTreeSet<String>,
}

/// What the person has filled in.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub unit: Unit,
    pub width: f64,
    pub height: f64,
    pub gap: f64,
    pub margin: f64,
    pub turning: Turning,
    pub copies: f64,
    pub seconds: f64,
    /// The roles that the person has given, the last one last.
    answers: Vec<Answer>,
    /// What nest made of each layer when it was last looked at.
    proposals: BTreeMap<Row, Proposal>,
    /// Why the last answer for a layer does not hold any more.
    reopened: BTreeMap<Row, String>,
    /// Selected objects, by their layer, of which only a look at the whole drawing tells where they lie.
    unseen: BTreeMap<String, BTreeSet<String>>,
    /// Layers that a refusal was about. What a text tells the person to set has to be in the list.
    named: BTreeSet<String>,
    /// The fields the person has typed in, by id. The others hold what we propose.
    pub typed: BTreeSet<&'static str>,
}

/// The number fields by id, with their labels.
const NUMBERS: [(&str, &str); 5] =
    [("width", "Width"), ("height", "Height"), ("gap", "Gap"), ("margin", "Margin"), ("copies", "Copies of each part")];

impl Form {
    pub fn new(unit: Unit) -> Self {
        // Round numbers in the unit people think in.
        let [width, height, gap, margin] = match unit.name {
            "inches" => [48.0, 24.0, 0.1, 0.25],
            "feet" => [4.0, 2.0, 0.01, 0.02],
            _ => [1000.0, 500.0, 2.0, 5.0].map(|mm| mm / unit.mm),
        };
        let (turning, copies, seconds) = (Turning::Any, 1.0, SECONDS[1]);
        let (answers, proposals, reopened, unseen, named, typed) = Default::default();
        Self {
            unit,
            width,
            height,
            gap,
            margin,
            turning,
            copies,
            seconds,
            answers,
            proposals,
            reopened,
            unseen,
            named,
            typed,
        }
    }

    /// The form for another drawing in the same unit: the sheet stays, the order doesn't.
    pub fn for_another(&self) -> Self {
        let (answers, proposals, reopened, unseen, named) = Default::default();
        let mut typed = self.typed.clone();
        typed.remove("copies");
        Self { copies: 1.0, answers, proposals, reopened, unseen, named, typed, ..self.clone() }
    }

    /// Takes another unit. What the person typed is never converted; what we proposed is proposed anew.
    pub fn set_unit(&mut self, unit: Unit) {
        let mut proposed = Self::new(unit);
        for (id, _) in NUMBERS {
            if !self.typed.contains(id) {
                *self.number(id) = *proposed.number(id);
            }
        }
        self.unit = unit;
    }

    fn number(&mut self, id: &str) -> &mut f64 {
        match id {
            "width" => &mut self.width,
            "height" => &mut self.height,
            "gap" => &mut self.gap,
            "margin" => &mut self.margin,
            _ => &mut self.copies,
        }
    }

    /// Takes over what the panel shows; `rows` are the layers it lists. What can't be read keeps its old value and
    /// is named.
    pub fn take(&mut self, panel: &PanelSnapshot, rows: &[Row]) -> Result<(), String> {
        let choice = |id: &str| match panel.values.get(id) {
            Some(DialogValue::Choice { index, .. }) => Some(*index),
            _ => None,
        };
        if let Some((_, turning)) = choice("turning").and_then(|i| TURNING.get(i)) {
            self.turning = *turning;
        }
        if let Some(seconds) = choice("seconds").and_then(|i| SECONDS.get(i)) {
            self.seconds = *seconds;
        }
        for row in rows {
            let picked = match panel.values.get(&layer_id(&row.layer)) {
                Some(DialogValue::Choice { text, .. }) => row.options().iter().find(|(name, _)| name == text),
                _ => None,
            };
            let Some((_, role)) = picked else { continue };
            if self.role(row) != Some(*role) {
                self.choose(row, *role);
            }
        }
        let mut wrong = Vec::new();
        for (id, label) in NUMBERS {
            match panel.values.get(id) {
                Some(DialogValue::Number(number)) if number == self.number(id) => {}
                Some(DialogValue::Number(number)) => {
                    *self.number(id) = *number;
                    self.typed.insert(id);
                }
                _ => wrong.push(label),
            }
        }
        // After the numbers: those that are still ours follow the unit.
        if let Some((_, unit)) = choice("unit").and_then(|i| UNNAMED.get(i)).filter(|_| !self.unit.known) {
            self.set_unit(*unit);
        }
        if wrong.is_empty() { Ok(()) } else { Err(format!("Give a number for: {}.", wrong.join(", "))) }
    }

    /// The person has picked something in the field `control`. For a layer that is a choice, also of what was there.
    pub fn touched(&mut self, control: &str, rows: &[Row]) {
        let row = rows.iter().find(|row| layer_id(&row.layer) == control);
        if let Some((row, role)) = row.and_then(|row| Some((row, self.role(row)?))) {
            self.choose(row, role);
        }
    }

    /// Keeps the role that the person has given a layer, with what it is about.
    pub fn choose(&mut self, row: &Row, role: Role) {
        if !row.selected && role != Role::LeaveOut {
            // What stops at everything has nothing to remember.
            return self.answers.retain(|old| old.row != *row);
        }
        let mut about = self.outlines_on(row);
        about.extend(self.unseen.get(&row.layer).filter(|_| row.selected).into_iter().flatten().cloned());
        self.answers.retain(|old| (&old.row, &old.about) != (row, &about));
        self.answers.push(Answer { row: row.clone(), role, about });
    }

    /// Looks at the drawing, or at what is selected in it alone: which roles are likely, and which outlines the roles
    /// that the person gives now are about.
    pub fn look(&mut self, objects: &[Object]) {
        let proposals = nest::proposals(objects);
        // A layer with nothing among `objects` stays as it was.
        self.proposals.retain(|row, _| !row.selected && !proposals.contains_key(&row.layer));
        self.reopened.retain(|row, _| self.proposals.contains_key(row));
        self.unseen.clear();
        let mut selected = BTreeSet::new();
        for object in objects.iter().filter(|object| object.selected && !read::is_own_layer(&object.layer)) {
            selected.insert(&object.layer);
            // Its extent is asked for when Nest is pressed. That it is there the person has seen.
            if let Geometry::Unsupported { bounds: None, .. } = object.geometry {
                self.unseen.entry(object.layer.clone()).or_default().insert(object.handle.clone());
            }
        }
        let rows = proposals.into_iter().map(|(layer, p)| (Row { selected: selected.contains(&layer), layer }, p));
        self.proposals.extend(rows);
        let last: BTreeMap<&Row, &Answer> = self.answers.iter().map(|answer| (&answer.row, answer)).collect();
        let open = last.into_iter().filter(|(row, _)| self.role(row).is_none() && !self.reopened.contains_key(row));
        let open: Vec<_> = open.map(|(row, last)| (row.clone(), self.what_is_new(last, objects))).collect();
        self.reopened.extend(open);
    }

    /// The layers that the panel lists: those of `rows`, and the others that have something to do with the selection,
    /// however far from it their objects are. To be asked for after `look`.
    pub fn rows(&self, objects: &[Object]) -> Vec<Row> {
        let round = self.proposals.iter().filter(|(row, proposal)| !row.selected && !proposal.outlines.is_empty());
        let round: BTreeSet<&str> = round.map(|(row, _)| row.layer.as_str()).collect();
        self.with_named(add(rows(objects), &round, objects), objects)
    }

    /// A list with the layers that a refusal was about.
    pub fn with_named(&self, rows: Vec<Row>, objects: &[Object]) -> Vec<Row> {
        add(rows, &self.named.iter().map(String::as_str).collect(), objects)
    }

    /// Keeps these layers in the list from now on.
    pub fn name(&mut self, layers: impl IntoIterator<Item = String>) {
        self.named.extend(layers);
    }

    /// Why an answer no longer holds, in one line.
    fn what_is_new(&self, last: &Answer, objects: &[Object]) -> String {
        let layer = &last.row.layer;
        let now = self.outlines_on(&last.row);
        let is_new = |o: &&Object| o.layer == *layer && now.contains(&o.handle) && !last.about.contains(&o.handle);
        let new: Vec<&Object> = objects.iter().filter(is_new).collect();
        let closed = |object: &Object| match &object.geometry {
            Geometry::Polyline { closed, .. } => *closed,
            shape => matches!(shape, Geometry::Circle { .. } | Geometry::Ellipse { .. } | Geometry::Unsupported { .. }),
        };
        let around = objects.iter().filter(|object| object.selected && closed(object));
        let around: Vec<Bounds> = around.filter_map(|object| read::bounds(&object.geometry)).collect();
        let inside = |object: &&Object| {
            let holds = |a: &Bounds, b: Bounds| a[0] < b[0] && a[1] < b[1] && b[2] < a[2] && b[3] < a[3];
            read::bounds(&object.geometry).is_some_and(|bounds| around.iter().any(|a| holds(a, bounds)))
        };
        let was = match last.role {
            Role::Cut => "set to Cut",
            Role::Mark => "set to Mark",
            Role::LeaveOut => "left out",
        };
        let (more, lie) = if new.len() == 1 { ("", "lies") } else { ("s", "lie") };
        // Loose lines make an outline together, nobody here knows how many of them.
        let what = if new.iter().all(|object| closed(object)) { "outline" } else { "line" };
        let place = if new.iter().all(inside) { "inside" } else { "in or round" };
        let layer = shown(layer);
        format!("Layer {layer} was {was}, but now {} {what}{more} on it {lie} {place} your parts.", new.len())
    }

    /// The handles of the outlines on a layer that a role for it is about.
    fn outlines_on(&self, row: &Row) -> BTreeSet<String> {
        let near = self.proposals.get(row).into_iter().flat_map(|proposal| &proposal.outlines);
        near.chain(self.question(row).into_iter().flat_map(|question| &question.outlines)).cloned().collect()
    }

    fn question(&self, row: &Row) -> Option<&Question> {
        self.proposals.get(row)?.role.as_ref().err()
    }

    /// The role of a layer: the last one that the person has given it for all the outlines that it is about now, or,
    /// where the person has never given it one, a guess. Without either it is open, and the person has to choose.
    fn role(&self, row: &Row) -> Option<Role> {
        let mut answers = self.answers.iter().rev().filter(|answer| answer.row == *row).peekable();
        if answers.peek().is_some() {
            let now = self.outlines_on(row);
            return answers.find(|answer| now.is_subset(&answer.about)).map(|answer| answer.role);
        }
        if row.selected { self.proposals.get(row)?.role.as_ref().ok().copied() } else { Some(Role::Mark) }
    }

    /// Why an open layer is asked about, in one line.
    fn reason(&self, row: &Row) -> Option<&String> {
        self.reopened.get(row).or_else(|| Some(&self.question(row)?.reason))
    }

    /// What the person has to know to choose for an open layer.
    fn help(&self, row: &Row) -> Option<String> {
        if let Some(question) = self.question(row) {
            return Some(question.text.clone());
        }
        let ways = match row.selected {
            true => "Holes: choose Cut. What only goes along with a part: choose Mark. Not needed: choose Leave out.",
            false => "If they belong to your parts, select them too. If not, choose Leave out.",
        };
        Some(format!("{} {ways}", self.reason(row)?))
    }

    /// The same for the first open layer.
    pub fn first_help(&self, rows: &[Row]) -> Option<String> {
        rows.iter().find(|row| self.role(row).is_none()).and_then(|row| self.help(row))
    }

    /// What the panel says each layer is, but for what is not selected and stops the nest.
    pub fn list(&self, rows: &[Row]) -> BTreeMap<String, &'static str> {
        let name = |row: &Row| {
            let role = self.role(row);
            row.options().iter().find(|(_, option)| Some(*option) == role).map_or(CHOOSE, |(name, _)| *name)
        };
        let counts = |row: &&Row| row.selected || self.role(row) != Some(Role::Mark);
        rows.iter().filter(counts).map(|row| (row.layer.clone(), name(row))).collect()
    }

    /// What Nest asks for while layers have no role.
    pub fn open(&self, rows: &[Row]) -> Option<String> {
        let open: Vec<&str> = rows.iter().filter(|row| self.role(row).is_none()).map(|row| shown(&row.layer)).collect();
        let (last, others) = open.split_last()?;
        Some(match others {
            [] => format!("Choose what layer {last} is"),
            _ => format!("Choose what layers {} and {last} are", others.join(", ")),
        })
    }

    /// Which fields for layers want an answer.
    pub fn marks(&self, rows: &[Row]) -> impl Iterator<Item = (String, DialogValue)> {
        let mark = |row: &Row| (format!("{}:invalid", layer_id(&row.layer)), self.role(row).is_none());
        rows.iter().map(mark).map(|(id, open)| (id, DialogValue::Invalid(open))).collect::<Vec<_>>().into_iter()
    }

    /// Whether a nest with these settings is still what the form asks for. A layer that was cut and is no longer
    /// selected changes nothing by itself: a click beside the parts is enough for that.
    pub fn asks_for(&self, rows: &[Row], settings: &Settings) -> bool {
        let same = |row: &Row| match settings.roles.get(&row.layer) {
            role if row.selected => self.role(row).as_ref() == role,
            None | Some(Role::Cut) => true,
            role => self.role(row).as_ref() == role,
        };
        settings.sheet == [self.width, self.height]
            && [settings.gap, settings.margin, settings.unit_mm] == [self.gap, self.margin, self.unit.mm]
            && (settings.turning, f64::from(settings.copies)) == (self.turning, self.copies)
            && rows.iter().all(same)
    }

    pub fn settings(&self, rows: &[Row]) -> Result<Settings, String> {
        let Self { width, height, gap, margin, copies, .. } = *self;
        let room = width.min(height) - 2.0 * margin;
        let wrong = [
            (width <= 0.0 || height <= 0.0, "The sheet needs a width and a height above zero."),
            (gap < 0.0 || margin < 0.0, "Gap and margin can't be below zero."),
            (width > 0.0 && height > 0.0 && room <= 0.0, "The margin leaves nothing of the sheet."),
            (copies.fract() != 0.0 || !(1.0..=10_000.0).contains(&copies), "Copies is a whole number from 1 to 10000."),
        ];
        if let Some((_, text)) = wrong.iter().find(|(wrong, _)| *wrong) {
            return Err((*text).to_owned());
        }
        if let Some(open) = self.open(rows) {
            return Err(format!("{open}."));
        }
        Ok(Settings {
            sheet: [width, height],
            gap,
            margin,
            turning: self.turning,
            copies: copies as u32,
            seconds: self.seconds,
            unit_mm: self.unit.mm,
            roles: rows.iter().filter_map(|row| Some((row.layer.clone(), self.role(row)?))).collect(),
        })
    }

    /// The panel with these values and layers.
    pub fn panel(&self, rows: &[Row]) -> PanelDef {
        let unit = self.unit.name;
        let choice = |id: &str, label: &str, options: Vec<String>, default_index: usize| DialogControl::Choice {
            id: id.into(),
            label: label.into(),
            options,
            default_index,
        };
        let names = |options: &[(&str, Role)]| options.iter().map(|(name, _)| (*name).to_owned()).collect::<Vec<_>>();
        let heading =
            |text: &str| DialogControl::StyledText { text: text.into(), style: TextStyle::Heading, align_h: None };
        let button = |id: &str, label: &str, style, action: &str| DialogControl::StyledButton {
            id: id.into(),
            label: label.into(),
            style,
            action: Some(action.into()),
            align_h: None,
            width: None,
        };

        let mut values = self.clone();
        let mut numbers = NUMBERS.map(|(id, label)| {
            let copies = id == "copies";
            DialogControl::Number {
                id: id.into(),
                label: label.into(),
                default: *values.number(id),
                min: Some(if copies { 1.0 } else { 0.0 }),
                max: None,
                step: copies.then_some(1.0),
            }
        });
        let mut controls = vec![heading(&format!("Sheet, in {unit}"))];
        if !self.unit.known {
            let index = UNNAMED.iter().position(|(_, unit)| *unit == self.unit).unwrap_or(0);
            let options = UNNAMED.iter().map(|(name, _)| (*name).to_owned()).collect();
            controls.push(choice("unit", "Drawing unit", options, index));
        }
        let copies = std::mem::replace(&mut numbers[4], heading("Layers"));
        controls.extend(numbers);
        if !rows.iter().any(|row| row.selected) {
            controls.push(DialogControl::InfoText { text: "Nothing is selected.".into(), align_h: None });
        }
        let others = rows.iter().position(|row| !row.selected);
        for (index, row) in rows.iter().enumerate() {
            if Some(index) == others {
                controls.push(heading("Layers not selected"));
            }
            let mut options = names(row.options());
            let role = self.role(row);
            let chosen = row.options().iter().position(|(_, option)| Some(*option) == role).unwrap_or_else(|| {
                options.insert(0, CHOOSE.to_owned());
                0
            });
            controls.push(choice(&layer_id(&row.layer), shown(&row.layer), options, chosen));
            if let Some(reason) = self.reason(row).filter(|_| role.is_none()) {
                controls.push(DialogControl::InfoText { text: reason.clone(), align_h: None });
            }
        }
        let turning = TURNING.iter().position(|(_, turning)| *turning == self.turning).unwrap_or(0);
        let seconds = SECONDS.iter().position(|seconds| *seconds == self.seconds).unwrap_or(1);
        controls.extend([
            heading("Nest"),
            copies,
            choice("turning", "Turning", TURNING.map(|(name, _)| name.to_owned()).to_vec(), turning),
            choice("seconds", "Search time", SECONDS.map(|seconds| format!("{seconds} s")).to_vec(), seconds),
        ]);
        let mut panel = PanelDef::new(ID, "Nestbolt").with_command("NEST").with_icon(IconKind::Svg(ICON));
        panel.controls = controls;
        // The buttons stand on the panel's bottom edge and the text above them, so that they stay where they are
        // when it grows.
        for row in rows.iter().filter(|row| self.role(row).is_none() || self.question(row).is_some()) {
            panel = panel.with_tooltip(layer_id(&row.layer), self.help(row).unwrap_or_default());
        }
        panel
            .with_tooltip("unit", "The drawing does not name its unit. What is a length of 1 in it?")
            .with_tooltip("gap", "The least distance between two parts")
            .with_tooltip("margin", "The least distance from a part to the edge of the sheet")
            .with_footer(DialogControl::Label { id: STATUS.into(), text: SELECT.into(), align_h: None })
            .with_footer(DialogControl::Row {
                controls: vec![
                    button("run", "Nest", ButtonStyle::Primary, "NEST_RUN"),
                    button("stop", "Stop", ButtonStyle::Normal, "NEST_STOP"),
                    button("place", "Place", ButtonStyle::Normal, "NEST_PLACE"),
                ],
                align_h: None,
                align_v: None,
            })
    }
}

const LAYER: &str = "layer ";

fn layer_id(layer: &str) -> String {
    format!("{LAYER}{layer}")
}

/// Adds these layers to a list as ones that are not selected, if it lacks them and the drawing has them.
fn add(mut rows: Vec<Row>, layers: &BTreeSet<&str>, objects: &[Object]) -> Vec<Row> {
    let there: BTreeSet<&str> = objects.iter().map(|object| object.layer.as_str()).collect();
    let listed: BTreeSet<String> = rows.iter().map(|row| row.layer.clone()).collect();
    let new = layers.iter().filter(|layer| there.contains(*layer) && !listed.contains(**layer));
    let new = new.filter(|layer| !read::is_own_layer(layer));
    rows.extend(new.map(|layer| Row { layer: (*layer).to_owned(), selected: false }));
    rows.sort_by(|a, b| (b.selected, &a.layer).cmp(&(a.selected, &b.layer)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(layer: &str, selected: bool, geometry: Geometry) -> Object {
        Object { handle: layer.into(), layer: layer.into(), selected, geometry, extent: None }
    }

    fn row(layer: &str, selected: bool) -> Row {
        Row { layer: layer.into(), selected }
    }

    /// An outline of 10 by 10 at (x, 0), or of another size.
    fn plate(handle: &str, layer: &str, x: f64, size: f64) -> Object {
        let low = (10.0 - size) / 2.0;
        let [x0, y0, x1, y1] = [x + low, low, x + low + size, low + size];
        let vertices = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|[x, y]| [x, y, 0.0, 0.0, 0.0]).to_vec();
        let geometry = Geometry::Polyline { vertices, closed: true };
        Object { handle: handle.into(), ..object(layer, true, geometry) }
    }

    fn hole(handle: &str, layer: &str, x: f64) -> Object {
        let geometry = Geometry::Circle { center: [x + 5.0, 5.0], radius: 2.0 };
        Object { handle: handle.into(), ..object(layer, true, geometry) }
    }

    #[test]
    fn units_come_from_the_drawing_or_are_asked_for() {
        assert_eq!(Unit::of(Some(4.0), None), Unit { name: "mm", mm: 1.0, known: true });
        assert_eq!(Unit::of(Some(1.0), Some(1.0)).mm, 25.4);
        assert_eq!(Unit::of(Some(0.0), Some(0.0)), Unit { name: "inches", mm: 25.4, known: false });
        assert_eq!(Unit::of(None, None), Unit { name: "mm", mm: 1.0, known: false });
        let metres = Form::new(Unit::of(Some(6.0), None));
        assert_eq!((metres.width, metres.gap), (1.0, 0.002));
    }

    #[test]
    fn the_list_has_the_selection_and_what_lies_near_it() {
        let circle = |x: f64| Geometry::Circle { center: [x, 0.0], radius: 10.0 };
        let kind = |blocks_nest| Geometry::Unsupported { what: "a block".into(), bounds: None, blocks_nest };
        let objects = [
            object("CUT", true, circle(0.0)),
            object("CUT", false, circle(0.0)),
            object("HOLES", false, circle(5.0)),
            object("FAR", false, circle(500.0)),
            object("nest_CUT", true, circle(700.0)),
            object("NEST_HOLES", true, circle(1.0)),
            object("LOST", false, kind(true)),
            object("DIM", false, kind(false)),
        ];
        let others = ["HOLES", "LOST", "NEST_HOLES"].map(|layer| row(layer, false));
        assert_eq!(rows(&objects), [&[row("CUT", true)][..], &others].concat());
    }

    /// A frame of four lines: none of them comes near the plate in it.
    fn frame(layer: &str) -> Vec<Object> {
        let c = [[-90.0, -90.0], [90.0, -90.0], [90.0, 90.0], [-90.0, 90.0]];
        let side = |n: usize| {
            let geometry = Geometry::Line { start: c[n], end: c[(n + 1) % 4] };
            Object { handle: format!("F{n}"), ..object(layer, false, geometry) }
        };
        (0..4).map(side).collect()
    }

    #[test]
    fn the_list_has_what_goes_round_the_selection() {
        let mut form = Form::new(Unit::of(Some(4.0), None));
        let objects = [
            &[
                plate("1", "CUT", 0.0, 10.0),
                object("FAR", false, Geometry::Circle { center: [500.0, 0.0], radius: 1.0 }),
            ][..],
            &frame("BORDER"),
        ]
        .concat();
        let cut = row("CUT", true);
        assert_eq!(rows(&objects), std::slice::from_ref(&cut));
        form.look(&objects);
        assert_eq!(form.rows(&objects), [cut.clone(), row("BORDER", false)]);
        // And what a refusal has named, as long as it is in the drawing.
        form.name(["FAR".to_owned(), "GONE".to_owned(), "NEST_CUT".to_owned()]);
        assert_eq!(form.rows(&objects), [cut.clone(), row("BORDER", false), row("FAR", false)]);
        form.choose(&row("FAR", false), Role::LeaveOut);
        assert_eq!(form.settings(&form.rows(&objects)).unwrap().roles["FAR"], Role::LeaveOut);
        assert_eq!(form.for_another().rows(&objects), [cut]);
    }

    #[test]
    fn a_layer_without_a_name_can_be_seen() {
        let form = Form::new(Unit::of(Some(4.0), None));
        let rows = [row("", true), row("CUT", true)];
        assert_eq!(form.open(&rows).unwrap(), "Choose what layers (no name) and CUT are");
        let shown = |control: &DialogControl| matches!(control, DialogControl::Choice { id, label, .. } if id == "layer " && label == "(no name)");
        assert!(form.panel(&rows).controls.iter().any(shown));
    }

    #[test]
    fn the_panel_gives_back_what_was_put_in() {
        let rows = [row("CUT", true), row("NOTES", false)];
        let mut form = Form::new(Unit::of(None, None));
        form.look(&[plate("1", "CUT", 0.0, 10.0)]);
        assert_eq!((form.role(&rows[0]), form.role(&rows[1])), (Some(Role::Cut), Some(Role::Mark)));
        let mut snapshot = PanelSnapshot {
            panel_id: ID.into(),
            plugin_id: String::new(),
            tab_id: 1,
            values: Default::default(),
            raw_text: Default::default(),
            errors: Vec::new(),
        };
        let choice = |index| DialogValue::Choice { index, text: String::new() };
        for (id, value) in [
            ("unit", choice(1)),
            ("turning", choice(1)),
            ("seconds", choice(2)),
            ("layer CUT", DialogValue::Choice { index: 1, text: "Mark".into() }),
            ("layer NOTES", DialogValue::Choice { index: 1, text: "Leave out".into() }),
            ("width", DialogValue::Number(96.0)),
            ("height", DialogValue::Number(48.0)),
            ("gap", DialogValue::Number(0.25)),
            ("margin", DialogValue::Number(0.5)),
        ] {
            snapshot.values.insert(id.into(), value);
        }
        assert_eq!(form.take(&snapshot, &rows).unwrap_err(), "Give a number for: Copies of each part.");
        snapshot.values.insert("copies".into(), DialogValue::Number(12.0));
        form.take(&snapshot, &rows).unwrap();
        let settings = form.settings(&rows).unwrap();
        assert_eq!((settings.sheet, settings.gap, settings.margin), ([96.0, 48.0], 0.25, 0.5));
        assert_eq!((settings.turning, settings.copies, settings.seconds), (Turning::Quarter, 12, 60.0));
        assert_eq!(settings.unit_mm, 25.4);
        assert_eq!(settings.roles, BTreeMap::from([("CUT".into(), Role::Mark), ("NOTES".into(), Role::LeaveOut)]));
        assert!(form.asks_for(&rows, &settings));
        // The person's Mark stays, whatever the guess.
        form.look(&[plate("1", "CUT", 0.0, 10.0), plate("2", "OTHER", 20.0, 10.0)]);
        assert_eq!(form.settings(&rows).unwrap(), settings);
        for (wrong, text) in [
            (Form { copies: 1.5, ..form.clone() }, "Copies is a whole number from 1 to 10000."),
            (Form { margin: 24.0, ..form.clone() }, "The margin leaves nothing of the sheet."),
            (Form { gap: -1.0, ..form.clone() }, "Gap and margin can't be below zero."),
            (Form { width: 0.0, ..form.clone() }, "The sheet needs a width and a height above zero."),
        ] {
            assert_eq!(wrong.settings(&rows).unwrap_err(), text);
        }
    }

    #[test]
    fn a_new_unit_changes_what_we_proposed_and_nothing_typed() {
        let mut form = Form::new(Unit::of(None, None));
        let mut snapshot = PanelSnapshot {
            panel_id: ID.into(),
            plugin_id: String::new(),
            tab_id: 1,
            values: Default::default(),
            raw_text: Default::default(),
            errors: Vec::new(),
        };
        for (id, number) in [("width", 60.0), ("height", 500.0), ("gap", 2.0), ("margin", 5.0), ("copies", 1.0)] {
            snapshot.values.insert(id.into(), DialogValue::Number(number));
        }
        snapshot.values.insert("unit".into(), DialogValue::Choice { index: 1, text: "Inches".into() });
        form.take(&snapshot, &[]).unwrap();
        assert_eq!((form.unit.name, form.width, form.height, form.gap, form.margin), ("inches", 60.0, 24.0, 0.1, 0.25));
        // The panel shows the new proposals now, and they stay ours.
        for (id, number) in [("height", 24.0), ("gap", 0.1), ("margin", 0.25)] {
            snapshot.values.insert(id.into(), DialogValue::Number(number));
        }
        snapshot.values.insert("unit".into(), DialogValue::Choice { index: 0, text: "Millimetres".into() });
        form.take(&snapshot, &[]).unwrap();
        assert_eq!((form.unit.name, form.width, form.height), ("mm", 60.0, 500.0));
    }

    #[test]
    fn a_layer_nobody_can_guess_has_to_be_chosen() {
        let rows = [row("FRAME", true), row("HOLES", true), row("X", true)];
        let mut form = Form::new(Unit::of(Some(4.0), None));
        let [frame, x] = [plate("F", "FRAME", 0.0, 10.0), plate("X", "X", 20.0, 10.0)];
        let holes = [hole("1", "HOLES", 0.0), hole("2", "HOLES", 20.0)];
        form.look(&[&holes[..], &[frame.clone(), x]].concat());
        assert_eq!(form.settings(&rows).unwrap_err(), "Choose what layers FRAME and X are.");
        assert!(form.first_help(&rows).unwrap().contains("on layer FRAME goes round 1 other."));
        let options = |form: &Form, layer: &str| {
            form.panel(&rows).controls.into_iter().find_map(|control| match control {
                DialogControl::Choice { id, options, default_index, .. } if id == layer_id(layer) => {
                    Some((options.len(), options[default_index].clone()))
                }
                _ => None,
            })
        };
        assert_eq!(options(&form, "FRAME").unwrap(), (4, CHOOSE.to_owned()));
        assert_eq!(options(&form, "HOLES").unwrap(), (3, "Cut".to_owned()));
        let reasons = |form: &Form| {
            let is_reason = |control: &&DialogControl| matches!(control, DialogControl::InfoText { .. });
            form.panel(&rows).controls.iter().filter(is_reason).count()
        };
        assert_eq!(reasons(&form), 2);
        // To touch it is not to choose; to pick a role is.
        form.touched("layer FRAME", &rows);
        assert_eq!(form.open(&rows[..2]).unwrap(), "Choose what layer FRAME is");
        form.choose(&rows[0], Role::LeaveOut);
        assert_eq!(options(&form, "FRAME").unwrap(), (3, "Leave out".to_owned()));
        assert!(reasons(&form) == 1 && form.first_help(&rows).unwrap().contains("on layer X goes round"));
        form.look(&[&holes[..], &[frame]].concat());
        assert!(form.settings(&rows[..2]).is_ok(), "an answer stays for the same outlines");
    }

    #[test]
    fn an_answer_holds_for_the_outlines_it_was_given_for() {
        let mut form = Form::new(Unit::of(Some(4.0), None));
        let zero = row("0", true);
        let (first, second) = (
            [plate("F", "0", 0.0, 10.0), plate("P", "CUT", 0.0, 5.0)],
            [plate("Q", "0", 20.0, 10.0), hole("H", "HOLES", 20.0)],
        );
        form.look(&first);
        form.choose(&zero, Role::LeaveOut);
        // Another plate, with a hole: asked again. Each of them keeps its own answer.
        form.look(&second);
        assert_eq!(form.role(&zero), None);
        assert_eq!(
            form.reason(&zero).unwrap(),
            "Layer 0 was left out, but now 1 outline on it lies in or round your parts."
        );
        form.choose(&zero, Role::Cut);
        for (look, role) in [(&first, Role::LeaveOut), (&second, Role::Cut)] {
            form.look(look);
            assert_eq!(form.role(&zero), Some(role));
        }
        form.look(&[first, second].concat());
        assert_eq!(form.role(&zero), None, "both of them");
    }

    #[test]
    fn an_answer_that_nobody_asked_for_covers_no_more() {
        // Left out for a legend's box beside the plate; then there are holes on that layer.
        let legend = [plate("P", "CUT", 0.0, 10.0), plate("B", "0", 20.0, 5.0)];
        let holed = |selected| {
            let hole = |handle, x| Object { selected, ..hole(handle, "0", x) };
            [plate("Q", "CUT", 40.0, 10.0), plate("R", "CUT", 60.0, 10.0), hole("1", 40.0), hole("2", 60.0)]
        };
        for selected in [true, false] {
            let mut form = Form::new(Unit::of(Some(4.0), None));
            let zero = row("0", selected);
            form.look(&legend.clone().map(|object| Object { selected: selected || object.layer == "CUT", ..object }));
            form.choose(&zero, Role::LeaveOut);
            assert_eq!(form.role(&zero), Some(Role::LeaveOut));
            form.look(&holed(selected));
            assert_eq!(form.role(&zero), None);
            let reason = "Layer 0 was left out, but now 2 outlines on it lie inside your parts.";
            assert_eq!(form.reason(&zero).unwrap(), reason);
            assert_eq!(form.open(std::slice::from_ref(&zero)).unwrap(), "Choose what layer 0 is");
            assert!(form.first_help(std::slice::from_ref(&zero)).unwrap().starts_with(reason));
            if !selected {
                // A look at the selection alone tells nothing about it.
                form.look(&holed(selected)[..1]);
                assert_eq!((form.role(&zero), form.reason(&zero).unwrap().as_str()), (None, reason));
            }
            // Said once more, now of the holes, too. Fewer of them are nothing new.
            form.choose(&zero, Role::LeaveOut);
            assert_eq!(form.role(&zero), Some(Role::LeaveOut));
            form.look(&holed(selected)[..3]);
            assert_eq!(form.role(&zero), Some(Role::LeaveOut));
        }
    }

    #[test]
    fn what_stops_the_nest_is_nothing_to_remember() {
        let mut form = Form::new(Unit::of(Some(4.0), None));
        let zero = row("0", false);
        form.choose(&zero, Role::LeaveOut);
        assert_eq!(form.list(std::slice::from_ref(&zero)), BTreeMap::from([("0".to_owned(), "Leave out")]));
        form.choose(&zero, Role::Mark);
        assert_eq!(form.role(&zero), Some(Role::Mark));
        assert!(form.list(std::slice::from_ref(&zero)).is_empty());
        // Selected, the same layer gets a guess of its own.
        form.look(&[plate("P", "0", 0.0, 10.0)]);
        assert_eq!(form.role(&row("0", true)), Some(Role::Cut));
    }
}
