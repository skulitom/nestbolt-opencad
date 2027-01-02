//! One nest: its own thread searches, a second one keeps the panel up to date while the person draws on.
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nest::{Layout, Notice, Object, Settings};
use ocs_plugin_api::drawing::DrawingObject;
use ocs_plugin_api::host::PluginRequestSender;
use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};

use serde_json::json;

use crate::state::Shared;
use crate::{panel, read};

/// Names a file that gets every placed layout and every refusal as JSON, for a check that is not ours.
const TRACE: &str = "NESTBOLT_OPENCAD_TRACE";

pub fn trace(content: &serde_json::Value) -> Result<(), String> {
    let Some(path) = std::env::var_os(TRACE) else { return Ok(()) };
    std::fs::write(path, content.to_string()).map_err(|error| format!("The trace can't be written: {error}."))
}

/// Why something was not done, and the objects it is about.
#[derive(Debug)]
pub struct Refusal {
    pub text: String,
    pub handles: Vec<String>,
}

impl<T: Into<String>> From<T> for Refusal {
    fn from(text: T) -> Self {
        Self { text: text.into(), handles: Vec::new() }
    }
}

impl Refusal {
    pub fn trace(&self) {
        // The refusal itself is what the person has to read.
        let _ = trace(&json!({ "refused": { "message": self.text, "handles": self.handles } }));
    }
}

pub fn handles(notices: &[Notice]) -> Vec<String> {
    notices.iter().flat_map(|notice| notice.handles.iter().cloned()).collect()
}

pub enum Phase {
    Reading,
    Searching,
    Done,
    Stopped,
    Refused(Vec<Notice>),
}

pub struct Run {
    pub number: u64,
    /// The drawing it belongs to.
    pub tab: u64,
    /// The drawing's unit, as the panel calls it.
    pub unit: &'static str,
    pub settings: Settings,
    /// Model space as it was read, and as nest got it.
    pub originals: Vec<DrawingObject>,
    pub objects: Arc<Vec<Object>>,
    pub phase: Phase,
    pub left: f64,
    /// The best layout so far, always a checked one.
    pub best: Option<Layout>,
    /// What nest took the drawing for: "32 parts, 118 holes, 40 marks. ..."
    pub understood: String,
    /// What nest left out.
    pub notes: Vec<Notice>,
    /// What the person should look at, in whole sentences.
    pub warnings: Vec<Notice>,
    pub parts: usize,
    /// How long nest needed to find the parts.
    pub prepared_in: Duration,
    pub placed: Option<Placed>,
    /// Whether the person has read how it ended.
    pub told: bool,
}

fn plural(count: usize, one: &str) -> String {
    let end = match one {
        "copy" if count != 1 => return format!("{count} copies"),
        _ if count == 1 => "",
        _ => "s",
    };
    format!("{count} {one}{end}")
}

fn texts(notices: &[Notice]) -> String {
    notices.iter().map(|notice| notice.text.as_str()).collect::<Vec<_>>().join(", ")
}

/// The reasons one a line, `most` of them.
pub fn reasons(notices: &[Notice], most: usize) -> String {
    let mut lines: Vec<String> = notices.iter().take(most).map(|notice| notice.text.clone()).collect();
    if notices.len() > most {
        lines.push(format!("And {} more, see the command line.", notices.len() - most));
    }
    lines.join("\n")
}

fn on_sheets(layout: &Layout) -> String {
    let copies = if layout.asked == 1 { "copy" } else { "copies" };
    format!("{} of {} {copies} on {}", layout.copies.len(), layout.asked, plural(layout.sheets, "sheet"))
}

/// A word about the drawing's unit when it makes every part huge or tiny against the sheet. `lengths` are the parts'
/// longer sides.
fn odd_unit(lengths: &[f64], sheet: [f64; 2], unit: &str) -> Option<String> {
    let sheet = sheet[0].max(sheet[1]);
    let (short, long) = lengths.iter().fold((f64::MAX, 0.0_f64), |(a, b), l| (a.min(*l), b.max(*l)));
    let (what, length) = match () {
        () if lengths.is_empty() => return None,
        () if short > 10.0 * sheet => ("shortest", short),
        () if long < sheet / 400.0 => ("longest", long),
        () => return None,
    };
    let length = (length * 1e4).round() / 1e4;
    Some(format!(
        "The {what} part is {length} {unit} long and the sheet {sheet} {unit}. \
         If the drawing is not meant in {unit}, change its unit with UNITS."
    ))
}

/// `38 of 40 copies on 2 sheets, checked. Not placed: 2 of part 3. Left out: layer NOTES (6 objects).`
pub fn summary(layout: &Layout, notes: &[Notice], sheet: &str) -> String {
    let mut text = match layout.copies.len() {
        0 => format!("Nothing fits the sheet of {sheet}."),
        _ => format!("{}, checked.", on_sheets(layout)),
    };
    for (what, notices) in [("Not placed", layout.unplaced.as_slice()), ("Left out", notes)] {
        if !notices.is_empty() {
            text += &format!(" {what}: {}.", texts(notices));
        }
    }
    text
}

/// Where the layout went.
pub struct Placed {
    /// The first sheet's edge.
    pub sheet: String,
    /// Whether it is in the drawing now: UNDO takes it out and REDO brings it back.
    pub there: bool,
    /// Whether the view went to it.
    pub in_view: bool,
}

impl Run {
    pub fn is_placed(&self) -> bool {
        self.placed.as_ref().is_some_and(|placed| placed.there)
    }

    pub fn over(&self) -> bool {
        !matches!(self.phase, Phase::Reading | Phase::Searching)
    }

    pub fn placeable(&self) -> Option<&Layout> {
        self.best.as_ref().filter(|layout| self.over() && !layout.copies.is_empty())
    }

    fn taken_for(&self, end: char) -> String {
        if self.understood.is_empty() { String::new() } else { format!("{}{end}", self.understood) }
    }

    /// What the panel says about it, or, with `all` of the reasons and warnings, the command line.
    pub fn text(&self, all: bool) -> String {
        let most = |panel| if all { usize::MAX } else { panel };
        let ended = |before: &str| {
            let Some(layout) = &self.best else { return format!("{before}There was no checked layout yet.") };
            // What stands in the sentence before the layout isn't said again after it.
            let said = |warning: &&Notice| !self.is_placed() && self.understood.contains(&warning.text);
            let warnings: Vec<Notice> = self.warnings.iter().filter(|warning| !said(warning)).cloned().collect();
            let warnings = reasons(&warnings, most(panel::WARNINGS));
            let sheet = format!("{} x {} {}", self.settings.sheet[0], self.settings.sheet[1], self.unit);
            let summary = format!("{} {}", summary(layout, &self.notes, &sheet), warnings.replace('\n', " "));
            let summary = summary.trim_end();
            match self.placed.as_ref().filter(|placed| placed.there) {
                _ if layout.copies.is_empty() => format!("{before}{}{summary}", self.taken_for(' ')),
                None => {
                    let taken_for = self.taken_for(' ');
                    format!("{before}{taken_for}{summary}\nPlace draws it to the right of your drawing.")
                }
                Some(placed) => {
                    let look = if placed.in_view { "" } else { " Zoom to extents to see it." };
                    format!("Placed to the right of your drawing: {summary}{look}\nUNDO takes it out again.")
                }
            }
        };
        match &self.phase {
            Phase::Reading => "Finding the parts.".into(),
            Phase::Searching => {
                let taken_for = self.taken_for('\n');
                let time = match self.left.ceil() {
                    left if left >= 1.0 => format!("{left} s left."),
                    _ => "Finishing.".into(),
                };
                match &self.best {
                    Some(layout) if self.left >= 1.0 => {
                        format!("{taken_for}{time} {} so far. You can press Stop now.", on_sheets(layout))
                    }
                    Some(layout) => format!("{taken_for}{time} {} so far.", on_sheets(layout)),
                    None => format!("{taken_for}{time} No layout yet."),
                }
            }
            Phase::Done => ended(""),
            Phase::Stopped => ended("Stopped. "),
            Phase::Refused(notices) => reasons(notices, most(panel::REASONS)),
        }
    }
}

/// Starts the current run's threads.
pub fn start(shared: &Arc<Shared>, run: &Run, sender: Option<Box<dyn PluginRequestSender>>) {
    let (number, tab) = (run.number, run.tab);
    let (objects, settings) = (Arc::clone(&run.objects), run.settings.clone());
    let worker = Arc::clone(shared);
    std::thread::spawn(move || search(&worker, number, &objects, &settings));
    if let Some(sender) = sender {
        let voice = Arc::clone(shared);
        std::thread::spawn(move || speak(&voice, number, tab, &*sender));
    }
}

/// The longer side of each part.
fn lengths(prepared: &nest::Prepared, objects: &[Object]) -> Vec<f64> {
    let boxes: HashMap<&str, _> =
        objects.iter().filter_map(|o| Some((o.handle.as_str(), read::bounds(&o.geometry)?))).collect();
    let part = |part| prepared.members(part).filter_map(|handle| boxes.get(handle).copied()).reduce(read::join);
    (0..prepared.parts).filter_map(part).map(|[x0, y0, x1, y1]| (x1 - x0).max(y1 - y0)).collect()
}

fn search(shared: &Shared, number: u64, objects: &[Object], settings: &Settings) {
    let started = Instant::now();
    let found = catch_unwind(AssertUnwindSafe(|| {
        let prepared = nest::prepare(objects, settings)?;
        shared.tell(number, |run| {
            run.prepared_in = started.elapsed();
            run.parts = prepared.parts;
            run.notes.clone_from(&prepared.notes);
            run.understood.clone_from(&prepared.understood);
            let odd = odd_unit(&lengths(&prepared, objects), settings.sheet, run.unit);
            let odd = odd.map(|text| Notice { text, handles: Vec::new() });
            run.warnings = odd.into_iter().chain(prepared.warnings.iter().cloned()).collect();
            (run.phase, run.left) = (Phase::Searching, settings.seconds);
        });
        nest::search(&prepared, &mut |left, best| {
            shared.tell(number, |run| {
                run.left = left;
                if best.is_some() {
                    run.best = best.cloned();
                }
            });
        })
    }));
    let found = found.unwrap_or_else(|_| {
        let text = "The search failed. Please report this with the drawing.".to_owned();
        Err(vec![Notice { text, handles: Vec::new() }])
    });
    shared.tell(number, |run| match found {
        Ok(layout) => (run.phase, run.best) = (Phase::Done, Some(layout)),
        Err(notices) => {
            Refusal { text: reasons(&notices, usize::MAX), handles: handles(&notices) }.trace();
            (run.phase, run.best) = (Phase::Refused(notices), None);
        }
    });
}

/// Says in the panel once a second how run `number` goes, and at last how it ended.
fn speak(shared: &Shared, number: u64, tab: u64, sender: &dyn PluginRequestSender) {
    let mut unanswered = 0;
    loop {
        // A request for a drawing that is not in front would wait until it is; this one is answered at any time.
        let front = sender.request(PluginRequest::GetTabId);
        let mut state = shared.lock();
        let shown = state.shown;
        let Some((_, drawing)) = state.run(number) else { return };
        let Some(run) = drawing.run.as_mut().filter(|run| !run.told) else { return };
        let over = run.over();
        match front {
            // Another drawing's values are in the panel until the program has said that this one is in front.
            Ok(PluginResponse::TabId(front)) if front == tab && shown.is_none_or(|shown| shown == tab) => {
                unanswered = 0;
                run.told = over;
                let text = run.text(true);
                let refused = matches!(run.phase, Phase::Refused(_));
                drawing.said = None;
                let relisted = drawing.relisted;
                // Posted with the state still locked: a newer run's text is always sent after this one.
                match relisted && shown == Some(tab) {
                    true => state.show(sender, tab),
                    false => state.show_text(sender, tab),
                }
                if over {
                    let _ = sender.post(match refused {
                        true => PluginRequest::PushError(text),
                        false => PluginRequest::PushInfo(text),
                    });
                    return;
                }
            }
            Ok(_) => unanswered = 0,
            Err(_) if unanswered == 5 => return,
            Err(_) => unanswered += 1,
        }
        let second = Duration::from_secs(1);
        if over {
            drop(state);
            std::thread::sleep(second);
        } else {
            drop(shared.ended.wait_timeout(state, second));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use nest::Copy;

    fn notice(text: &str) -> Notice {
        Notice { text: text.into(), handles: Vec::new() }
    }

    pub fn layout(placed: u32, asked: usize) -> Layout {
        let copy = |number| Copy { part: 0, number, sheet: 0, turn_deg: 0.0, shift: [0.0; 2], members: Vec::new() };
        Layout { sheets: 2, sheet_step: 1.0, copies: (1..=placed).map(copy).collect(), unplaced: Vec::new(), asked }
    }

    pub fn run(number: u64) -> Run {
        Run {
            number,
            tab: 1,
            unit: "mm",
            settings: Settings {
                sheet: [100.0, 50.0],
                gap: 1.0,
                margin: 1.0,
                turning: nest::Turning::Any,
                copies: 1,
                seconds: 10.0,
                unit_mm: 1.0,
                roles: Default::default(),
            },
            originals: Vec::new(),
            objects: Default::default(),
            phase: Phase::Searching,
            left: 3.2,
            best: None,
            understood: "2 parts, 3 holes.".into(),
            notes: Vec::new(),
            warnings: Vec::new(),
            parts: 1,
            prepared_in: Duration::ZERO,
            placed: None,
            told: false,
        }
    }

    #[test]
    fn one_line_says_how_it_ended() {
        let mut found = layout(38, 40);
        found.unplaced = vec![notice("2 of part 3")];
        let notes = [notice("layer NOTES (6 objects)"), notice("2 texts outside every part")];
        assert_eq!(
            summary(&found, &notes, "100 x 50 mm"),
            "38 of 40 copies on 2 sheets, checked. Not placed: 2 of part 3. \
             Left out: layer NOTES (6 objects), 2 texts outside every part."
        );
        let one = Layout { sheets: 1, ..layout(1, 1) };
        assert_eq!(summary(&one, &[], ""), "1 of 1 copy on 1 sheet, checked.");
        let none = Layout { sheets: 0, unplaced: vec![notice("4 of part 1")], ..layout(0, 4) };
        assert_eq!(summary(&none, &[], "1 x 0.5 m"), "Nothing fits the sheet of 1 x 0.5 m. Not placed: 4 of part 1.");
    }

    #[test]
    fn an_odd_unit_is_named() {
        let huge = odd_unit(&[200.0, 90.0], [1.0, 0.5], "m").unwrap();
        assert!(huge.starts_with("The shortest part is 90 m long and the sheet 1 m."), "{huge}");
        let tiny = odd_unit(&[0.2, 0.01], [1000.0, 500.0], "mm").unwrap();
        assert!(tiny.starts_with("The longest part is 0.2 mm long and the sheet 1000 mm."), "{tiny}");
        assert_eq!(odd_unit(&[1200.0, 3.0], [1000.0, 500.0], "mm"), None);
        assert_eq!(odd_unit(&[], [1.0, 1.0], "mm"), None);
    }

    #[test]
    fn the_panel_follows_the_run() {
        let mut run = run(1);
        assert_eq!(run.text(false), "2 parts, 3 holes.\n4 s left. No layout yet.");
        run.best = Some(layout(3, 4));
        assert_eq!(
            run.text(false),
            "2 parts, 3 holes.\n4 s left. 3 of 4 copies on 2 sheets so far. You can press Stop now."
        );
        assert!(run.placeable().is_none(), "not while it searches");
        run.phase = Phase::Stopped;
        assert!(run.text(false).starts_with("Stopped. 2 parts, 3 holes. 3 of 4 copies on 2 sheets, checked."));
        assert!(run.placeable().is_some());
        run.best = Some(layout(0, 4));
        assert!(run.placeable().is_none());
        run.best = None;
        assert_eq!(run.text(false), "Stopped. There was no checked layout yet.");
        run.best = Some(layout(4, 4));
        run.placed = Some(Placed { sheet: "2F".into(), there: true, in_view: false });
        assert_eq!(
            run.text(false),
            "Placed to the right of your drawing: 4 of 4 copies on 2 sheets, checked. Zoom to extents to see it.\n\
             UNDO takes it out again."
        );
        run.warnings = vec![notice("The text 22 runs out of part 1.")];
        assert!(run.text(false).contains("on 2 sheets, checked. The text 22 runs out of part 1. Zoom"));
        run.understood = "2 parts. The text 22 runs out of part 1.".into();
        assert_eq!(run.text(true).matches("The text 22").count(), 1);
        run.placed.as_mut().unwrap().there = false;
        assert_eq!(run.text(true).matches("The text 22").count(), 1);
        assert!(run.text(false).ends_with("Place draws it to the right of your drawing."));
        run.phase = Phase::Refused((0..4).map(|n| notice(&format!("Reason {n}."))).collect());
        assert_eq!(run.text(false), "Reason 0.\nAnd 3 more, see the command line.");
        assert_eq!(run.text(true), "Reason 0.\nReason 1.\nReason 2.\nReason 3.");
    }
}
