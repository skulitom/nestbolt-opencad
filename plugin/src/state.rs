//! What the plugin keeps of each open drawing, and which of them the panel shows.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Condvar, Mutex, MutexGuard};

use ocs_plugin_api::dialog::DialogValue;
use ocs_plugin_api::host::PluginRequestSender;
use ocs_plugin_api::ipc::protocol::PluginRequest;

use crate::panel::{self, Form, Row, Unit};
use crate::run::{Phase, Run};

pub struct Drawing {
    pub form: Form,
    pub rows: Vec<Row>,
    /// The selection that the rows and roles are from.
    pub selected: Vec<String>,
    /// The last nest, running or over.
    pub run: Option<Run>,
    /// An answer to a button, shown until something changes.
    pub said: Option<String>,
    /// Whether the list has layers that the panel doesn't show yet.
    pub relisted: bool,
}

/// Instead of the last nest's text, which is about other settings than those above it.
const CHANGED: &str = "The panel has changed. Press Nest.";

impl Drawing {
    /// `like` is the form of a drawing before it: the same machine has the same sheets.
    pub fn new(unit: Unit, like: Option<&Form>) -> Self {
        let form = like.filter(|form| form.unit == unit).map_or_else(|| Form::new(unit), Form::for_another);
        Self { form, rows: Vec::new(), selected: Vec::new(), run: None, said: None, relisted: false }
    }

    /// Adds the layers that the last nest's refusal is about to the list, if they aren't in it. What was selected when
    /// that nest began is there already, unless the person has selected something else since.
    fn list_what_is_named(&mut self) {
        let Some(Run { phase: Phase::Refused(notices), objects, .. }) = &self.run else { return };
        let about: HashSet<&str> = notices.iter().flat_map(|n| &n.handles).map(String::as_str).collect();
        let was_selected: HashSet<&str> = objects.iter().filter(|o| o.selected).map(|o| o.layer.as_str()).collect();
        let about = objects.iter().filter(|o| about.contains(o.handle.as_str()));
        let layers = about.map(|o| &o.layer).filter(|layer| !was_selected.contains(layer.as_str()));
        let layers: BTreeSet<&String> = layers.collect();
        let listed = self.rows.len();
        self.form.name(layers.iter().map(|layer| (*layer).clone()));
        self.rows = self.form.with_named(std::mem::take(&mut self.rows), objects);
        self.relisted = self.rows.len() > listed;
    }

    /// Takes the drawing's unit, if it is another now. A person's own answer for a drawing without one stays.
    pub fn take_unit(&mut self, unit: Unit) -> bool {
        let new = self.form.unit != unit && (self.form.unit.known || unit.known);
        if new {
            self.form.set_unit(unit);
        }
        new
    }

    /// Whether the last nest's layout could be placed now.
    fn can_place(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.placeable().is_some() && !run.is_placed())
    }

    pub fn text(&self) -> String {
        let mut said = self.said.clone();
        // A search that goes on, or a layer that is still open, stands below every answer.
        let below = if let Some(run) = self.run.as_ref().filter(|run| !run.over()) {
            Some(run.text(false))
        } else if let Some(open) = self.form.open(&self.rows) {
            said.get_or_insert_with(|| format!("{open}, then press Nest."));
            self.form.first_help(&self.rows)
        } else {
            None
        };
        if said.is_some() || below.is_some() {
            return said.into_iter().chain(below).collect::<Vec<_>>().join("\n");
        }
        match &self.run {
            Some(run) if self.form.asks_for(&self.rows, &run.settings) => run.text(false),
            Some(_) if self.can_place() => format!("{CHANGED} Place still draws the layout from before."),
            Some(run) if run.is_placed() => format!("The last layout is placed. UNDO takes it out again.\n{CHANGED}"),
            Some(_) => CHANGED.into(),
            None if self.rows.iter().any(|row| row.selected) => "Check the layers, then press Nest.".into(),
            None => panel::SELECT.into(),
        }
    }

    /// The text and the buttons that make sense now.
    fn values(&self) -> HashMap<String, DialogValue> {
        let run = self.run.as_ref();
        let mut values: HashMap<_, _> = self.form.marks(&self.rows).collect();
        values.extend([
            (panel::STATUS.to_owned(), DialogValue::Text(self.text())),
            ("stop".to_owned(), DialogValue::Enabled(run.is_some_and(|run| !run.over()))),
            ("place".to_owned(), DialogValue::Enabled(self.can_place())),
        ]);
        values
    }
}

#[derive(Default)]
pub struct State {
    /// Counts the runs of all drawings.
    pub runs: u64,
    /// By the id of their tab.
    pub drawings: BTreeMap<u64, Drawing>,
    /// The drawing whose values the panel shows; none while nobody sees the panel.
    pub shown: Option<u64>,
    /// The form used last.
    pub last: Option<Form>,
}

impl State {
    pub fn run(&mut self, number: u64) -> Option<(&u64, &mut Drawing)> {
        self.drawings.iter_mut().find(|(_, drawing)| drawing.run.as_ref().is_some_and(|run| run.number == number))
    }

    /// Before the panel shows another drawing: its form is the pattern for new ones, and its last answer is old.
    pub fn leave(&mut self) {
        if let Some(drawing) = self.shown.and_then(|tab| self.drawings.get_mut(&tab)) {
            drawing.said = None;
            if !drawing.form.typed.is_empty() {
                self.last = Some(drawing.form.clone());
            }
        }
    }

    /// Puts all of drawing `tab` in the panel. Everything is posted: a request that waits for its answer could wait
    /// until the drawing is in front again, with the state locked.
    pub fn show(&mut self, sender: &dyn PluginRequestSender, tab: u64) {
        let Some(drawing) = self.drawings.get_mut(&tab) else { return };
        drawing.relisted = false;
        self.shown = Some(tab);
        let _ = sender.post(PluginRequest::RegisterPanel(drawing.form.panel(&drawing.rows)));
        self.show_text(sender, tab);
    }

    /// Puts drawing `tab`'s text and buttons in the panel, if the panel shows that drawing.
    pub fn show_text(&self, sender: &dyn PluginRequestSender, tab: u64) {
        if let Some(drawing) = self.drawings.get(&tab).filter(|_| self.shown == Some(tab)) {
            let _ = sender.post(PluginRequest::UpdatePanel { panel_id: panel::ID.into(), values: drawing.values() });
        }
    }
}

#[derive(Default)]
pub struct Shared {
    state: Mutex<State>,
    pub ended: Condvar,
}

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes run `number`, unless it is over or another has taken its place: a late answer changes nothing.
    pub fn tell(&self, number: u64, change: impl FnOnce(&mut Run)) {
        let mut state = self.lock();
        let Some((_, drawing)) = state.run(number) else { return };
        if let Some(run) = drawing.run.as_mut().filter(|run| !run.over()) {
            change(run);
            if run.over() {
                drawing.list_what_is_named();
                self.ended.notify_all();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::tests::{layout, run};

    fn drawing(run: Option<Run>) -> Drawing {
        Drawing { run, ..Drawing::new(Unit::of(Some(4.0), None), None) }
    }

    #[test]
    fn a_late_answer_changes_nothing() {
        let shared = Shared::default();
        shared.lock().drawings = [(1, drawing(Some(run(2)))), (7, drawing(Some(run(3))))].into();
        let best = |tab| shared.lock().drawings[&tab].run.as_ref().unwrap().best.is_some();
        shared.tell(1, |run| run.best = Some(layout(1, 1)));
        assert!(!best(1) && !best(7), "of an older run");
        shared.tell(3, |run| run.best = Some(layout(1, 1)));
        assert!(!best(1) && best(7), "each drawing has its own");
        shared.lock().run(2).unwrap().1.run.as_mut().unwrap().phase = Phase::Stopped;
        shared.tell(2, |run| run.best = Some(layout(1, 1)));
        assert!(!best(1), "of a stopped run");
    }

    #[test]
    fn a_refusal_adds_its_layers_to_the_list() {
        let row = |layer: &str, selected| Row { layer: layer.into(), selected };
        let (cut, frame) = (row("CUT", true), row("FRAME", false));
        // Since the search began, something on SECOND may have been selected instead.
        let second = row("SECOND", true);
        for (listed, about, rows, relisted) in [
            ([cut.clone()], "2", vec![cut.clone(), frame.clone()], true),
            ([cut.clone()], "1", vec![cut], false),
            ([second.clone()], "2", vec![second.clone(), frame], true),
            ([second.clone()], "1", vec![second], false),
        ] {
            // Only what lies near the selection is listed at first.
            let object = |handle: &str, layer: &str, at: f64| nest::Object {
                handle: handle.into(),
                layer: layer.into(),
                selected: layer == "CUT",
                geometry: nest::Geometry::Line { start: [at; 2], end: [at + 1.0, at] },
                extent: None,
            };
            let all = [("1", "CUT", 0.0), ("2", "FRAME", 90.0), ("3", "FAR", 99.0), ("4", "SECOND", 200.0)];
            let objects = all.map(|(handle, layer, at)| object(handle, layer, at)).to_vec();
            let searched = Run { objects: std::sync::Arc::new(objects), ..run(1) };
            let shared = Shared::default();
            let before = Drawing { rows: listed.to_vec(), ..drawing(Some(searched)) };
            shared.lock().drawings = [(1, before)].into();
            let notice = nest::Notice { text: "3 parts lie inside something.".into(), handles: vec![about.into()] };
            shared.tell(1, |run| run.phase = Phase::Refused(vec![notice]));
            let state = shared.lock();
            let drawing = &state.drawings[&1];
            assert_eq!((&drawing.rows, drawing.relisted), (&rows, relisted), "{about}");
        }
    }

    #[test]
    fn the_text_is_about_what_is_there_now() {
        let mut drawing = drawing(None);
        assert_eq!(drawing.text(), panel::SELECT);
        drawing.rows = vec![Row { layer: "CUT".into(), selected: true }];
        assert_eq!(drawing.text(), "Choose what layer CUT is, then press Nest.");
        let cut = drawing.rows[0].clone();
        drawing.form.choose(&cut, nest::Role::Cut);
        assert_eq!(drawing.text(), "Check the layers, then press Nest.");
        drawing.run = Some(run(1));
        drawing.said = Some("Still searching.".into());
        assert_eq!(drawing.text(), "Still searching.\n2 parts, 3 holes.\n4 s left. No layout yet.");
        let settings = drawing.form.settings(&drawing.rows).unwrap();
        let run = drawing.run.as_mut().unwrap();
        (run.phase, run.settings) = (Phase::Done, settings);
        assert_eq!(drawing.text(), "Still searching.");
        drawing.said = None;
        assert!(drawing.text().starts_with("There was no checked layout"));
        let run = drawing.run.as_mut().unwrap();
        run.best = Some(layout(1, 1));
        assert!(drawing.text().starts_with("2 parts, 3 holes. 1 of 1 copy"), "{}", drawing.text());
        drawing.form.width += 1.0;
        assert_eq!(drawing.text(), format!("{CHANGED} Place still draws the layout from before."));
        drawing.run.as_mut().unwrap().best = Some(layout(0, 1));
        assert_eq!(drawing.text(), CHANGED);
        drawing.run.as_mut().unwrap().settings = drawing.form.settings(&drawing.rows).unwrap();
        assert!(drawing.text().starts_with("2 parts, 3 holes. Nothing fits the sheet"));
        // Every role counts, also from Mark to Leave out, and so does a layer that is new in the selection.
        drawing.form.choose(&cut, nest::Role::Mark);
        drawing.run.as_mut().unwrap().settings = drawing.form.settings(&drawing.rows).unwrap();
        assert_ne!(drawing.text(), CHANGED);
        drawing.form.choose(&cut, nest::Role::LeaveOut);
        assert_eq!(drawing.text(), CHANGED);
        let sinks = Row { layer: "SINKS".into(), selected: true };
        for row in [&cut, &sinks] {
            drawing.form.choose(row, nest::Role::Mark);
        }
        drawing.rows.push(sinks);
        assert_eq!(drawing.text(), CHANGED);
        // Nothing selected any more: the nest is still what it was.
        drawing.rows.clear();
        assert_ne!(drawing.text(), CHANGED);
    }

    #[test]
    fn another_drawing_starts_with_the_sheet_and_its_own_order() {
        let mm = Unit::of(Some(4.0), None);
        let mut form = Form::new(mm);
        (form.width, form.copies) = (3000.0, 12.0);
        let cut = Row { layer: "CUT".into(), selected: false };
        form.choose(&cut, nest::Role::LeaveOut);
        let next = Drawing::new(mm, Some(&form)).form;
        assert_eq!((next.width, next.copies, next.list(&[cut]).len()), (3000.0, 1.0, 0));
        assert_eq!(Drawing::new(Unit::of(Some(1.0), None), Some(&form)).form.width, 48.0);
    }
}
