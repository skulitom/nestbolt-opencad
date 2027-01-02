//! Nestbolt inside Open CAD Studio: nests the selected objects on sheets and draws the result beside them.
//! The panel's buttons are commands of ours, so the program gives them the right to change the drawing.
mod extent;
mod panel;
mod place;
mod read;
mod run;
mod state;
mod write;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use nest::Object;
use ocs_plugin_api::drawing::DrawingObject;
use ocs_plugin_api::host::{BuiltinPlugin, CommandRequest, Handle, HostApi, HostNotification, HostSettingValue};
use ocs_plugin_api::manifest::{ApiVersion, PluginManifest};
use ocs_plugin_api::ribbon::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

use panel::{Form, Row, Unit};
use read::{Bounds, Reader};
use run::{Phase, Placed, Refusal, Run};
use state::{Drawing, Shared, State};

static MANIFEST: PluginManifest = PluginManifest {
    id: "skulitom.nestbolt",
    name: "Nestbolt",
    version: env!("CARGO_PKG_VERSION"),
    description: env!("CARGO_PKG_DESCRIPTION"),
    api_version: ApiVersion::CURRENT,
    ribbon_order: 60,
    xdata_apps: &[],
    command_prefixes: &["NEST"],
};
/// Handles a message names at most.
const NAMED: usize = 5;

struct Tab;

impl CadModule for Tab {
    fn id(&self) -> &'static str {
        "nestbolt"
    }
    fn title(&self) -> &'static str {
        "Nestbolt"
    }
    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GROUPS: OnceLock<Vec<RibbonGroup>> = OnceLock::new();
        GROUPS.get_or_init(|| {
            let tool = ToolDef {
                id: "NEST",
                label: "Nest parts",
                icon: IconKind::Svg(panel::ICON),
                event: ModuleEvent::Command("NEST".into()),
            };
            vec![RibbonGroup { title: "Sheets", tools: vec![RibbonItem::LargeTool(tool)] }]
        })
    }
}

#[derive(Default)]
struct Nestbolt {
    shared: Arc<Shared>,
}

fn variable(host: &dyn HostApi, name: &str) -> Option<f64> {
    match host.system_variable(name)? {
        HostSettingValue::Number(number) => Some(number),
        HostSettingValue::Text(text) => text.trim().parse().ok(),
    }
}

fn unit(host: &dyn HostApi) -> Unit {
    Unit::of(variable(host, "INSUNITS"), variable(host, "MEASUREMENT"))
}

fn selection(host: &dyn HostApi) -> Vec<String> {
    host.selection().iter().map(|handle| format!("{:X}", handle.value())).collect()
}

/// The selected objects as nest sees them, without a look at the rest of the drawing.
fn selected_objects(host: &mut dyn HostApi, selected: &[String]) -> Result<Vec<Object>, String> {
    let objects = Reader::new(host).named(selected)?;
    Ok(objects.iter().map(|object| read::as_object(object, true)).collect())
}

/// Reads model space and brings drawing `tab` up to date with it.
fn survey(host: &mut dyn HostApi, state: &mut State, tab: u64) -> Result<(Vec<DrawingObject>, Vec<Object>), String> {
    let (unit, selected) = (unit(host), selection(host));
    let mut reader = Reader::new(host);
    let originals = reader.model_space()?;
    let objects = read::objects(&mut reader, &originals, &selected)?;
    let last = state.last.as_ref();
    let drawing = state.drawings.entry(tab).or_insert_with(|| Drawing::new(unit, last));
    drawing.take_unit(unit);
    drawing.form.look(&objects);
    drawing.rows = drawing.form.rows(&objects);
    drawing.selected = selected;
    Ok((originals, objects))
}

/// Shows `area` in the drawing. A view is no step for UNDO. Says whether it worked: a person can switch off that
/// plugins run commands, and a layout doesn't show model space.
fn look_at(host: &mut dyn HostApi, [x0, y0, x1, y1]: Bounds) -> bool {
    if variable(host, "TILEMODE") != Some(1.0) {
        return false;
    }
    let (dx, dy) = ((x1 - x0) * 0.05, (y1 - y0) * 0.05);
    let steps = [
        CommandRequest::Start { name: "ZW".into() },
        CommandRequest::Point { point: [x0 - dx, y0 - dy, 0.0] },
        CommandRequest::Point { point: [x1 + dx, y1 + dy, 0.0] },
    ];
    for (step, request) in steps.into_iter().enumerate() {
        if !host.run_command(request).is_ok_and(|outcome| outcome.error.is_none()) {
            if step > 0 {
                let _ = host.run_command(CommandRequest::Cancel);
            }
            return false;
        }
    }
    true
}

fn unread(error: String) -> String {
    format!("The drawing can't be read: {error}. Press Nest again.")
}

fn gone(handles: &[String]) -> String {
    let more = if handles.len() > NAMED { ", ..." } else { "" };
    let names = format!("{}{more}", handles[..handles.len().min(NAMED)].join(", "));
    let what = match handles.len() {
        1 => format!("object {names} is"),
        count => format!("{count} of the nested objects ({names}) are"),
    };
    format!("Not placed: {what} gone or changed since. Press Nest again.")
}

impl Nestbolt {
    /// NEST: opens the panel with the selection's layers.
    fn open(host: &mut dyn HostApi, state: &mut State, tab: u64) -> Result<Option<String>, Refusal> {
        let read = survey(host, state, tab);
        host.toggle_panel(panel::ID, Some(true));
        state.shown = Some(tab);
        read.map_err(unread)?;
        Ok(None)
    }

    /// NEST_RUN: reads the drawing, and starts the search with what the panel says.
    fn run(
        &self,
        host: &mut dyn HostApi,
        state: &mut State,
        tab: u64,
        form: Result<(), String>,
    ) -> Result<Option<String>, Refusal> {
        let mut listed = Default::default();
        if let Some(drawing) = state.drawings.get_mut(&tab) {
            // Whatever comes now, the layout of an earlier press is not the answer to this one.
            drawing.run = None;
            listed = drawing.form.list(&drawing.rows);
        }
        form?;
        let (originals, mut objects) = survey(host, state, tab).map_err(unread)?;
        let number = state.runs + 1;
        let drawing = state.drawings.get_mut(&tab).ok_or("The drawing is gone.")?;
        if !drawing.rows.iter().any(|row| row.selected) {
            return Err(format!("Nothing is selected in model space. {}", panel::SELECT).into());
        }
        // Nothing is nested as something that the person has not seen in the panel.
        let list = drawing.form.list(&drawing.rows);
        let new: Vec<String> = list
            .iter()
            .filter(|(layer, role)| **role != panel::CHOOSE && listed.get(*layer) != Some(*role))
            .map(|(layer, role)| format!("{} ({role})", nest::shown(layer)))
            .collect();
        if !new.is_empty() {
            let new = new.join(", ");
            host.toggle_panel(panel::ID, Some(true));
            state.shown = Some(tab);
            return Ok(Some(format!("New in the list: {new}. Check the layers, then press Nest again.")));
        }
        let settings = drawing.form.settings(&drawing.rows)?;
        place::free_layers(&objects, &settings, &Reader::new(host).layers().map_err(unread)?)
            .map_err(|shut| format!("{shut} Then press Nest again."))?;
        let reasons = place::mark_refused(host, &originals, &mut objects, &settings).map_err(unread)?;
        for reason in reasons.iter().take(NAMED) {
            host.push_info(reason);
        }
        let run = drawing.run.insert(Run {
            number,
            tab,
            unit: drawing.form.unit.name,
            settings,
            originals,
            objects: Arc::new(objects),
            phase: Phase::Reading,
            left: 0.0,
            best: None,
            understood: String::new(),
            notes: Vec::new(),
            warnings: Vec::new(),
            parts: 0,
            prepared_in: Duration::ZERO,
            placed: None,
            told: false,
        });
        run::start(&self.shared, run, host.plugin_request_sender());
        state.runs = number;
        Ok(None)
    }

    /// NEST_STOP: keeps the best checked layout. The engine has no way to stop, so its thread runs to its end unheard.
    fn stop(state: &mut State, tab: u64) -> Result<Option<String>, Refusal> {
        let run = state.drawings.get_mut(&tab).and_then(|drawing| drawing.run.as_mut());
        let run = run.filter(|run| !run.over()).ok_or("No search is running.")?;
        (run.phase, run.told) = (Phase::Stopped, true);
        Ok(None)
    }

    /// NEST_PLACE: draws the layout beside everything else, as one step for UNDO.
    fn place(host: &mut dyn HostApi, state: &mut State, tab: u64) -> Result<Option<String>, Refusal> {
        let (form, run) = state.drawings.get_mut(&tab).map(|drawing| (&drawing.form, drawing.run.as_mut())).unzip();
        let run = run.flatten().ok_or("There is no nest of this drawing to place. Press Nest first.")?;
        if !run.over() {
            return Err("Still searching. Wait, or press Stop to keep the best layout so far.".into());
        }
        let layout = run.placeable().ok_or("There is no layout to place. Press Nest first.")?.clone();
        // What stands in the way for a moment only: the layout is still good.
        let again = |error: String| format!("Not placed: {error}. Press Place again.");
        let selected = host.selection();
        let mut reader = Reader::new(host);
        let now = reader.model_space().map_err(again)?;
        let placed = run.placed.as_ref().map(|placed| placed.sheet.as_str());
        if placed.is_some() && now.iter().any(|object| object.handle.as_deref() == placed) {
            return Err("This nest is in the drawing already. UNDO takes it out.".into());
        }
        // The tab alone does not tell the drawing: another one can have been opened in it.
        let changed = place::changed(&run.objects, &run.settings, &run.originals, &now);
        if !changed.is_empty() {
            return Err(Refusal { text: gone(&changed), handles: changed });
        }
        if run.originals != now {
            // Something new may lie inside a part now, and would be missing from its copies.
            if run.prepared_in > Duration::from_secs(8) {
                return Err("Not placed: the drawing changed since. Press Nest again.".into());
            }
            let nested: Vec<String> =
                run.objects.iter().filter(|object| object.selected).map(|object| object.handle.clone()).collect();
            let objects = read::objects(&mut reader, &now, &nested).map_err(again)?;
            let not_placed =
                |reason: &str| format!("Not placed: the drawing changed since.\n{reason}\nThen press Nest again.");
            // What the person has said of a layer was not about an outline that is new on it.
            let asked = form.cloned().and_then(|mut form| {
                form.look(&objects);
                form.first_help(&form.rows(&objects))
            });
            if let Some(asked) = asked {
                return Err(not_placed(&asked).into());
            }
            // What is only told has to be read before anything is placed, like all that Nest has said.
            let is_new = |warning: &nest::Notice| run.warnings.iter().all(|known| known.text != warning.text);
            let new = match nest::prepare(&objects, &run.settings) {
                Err(notices) => notices,
                Ok(prepared) => prepared.warnings.into_iter().filter(is_new).collect(),
            };
            if let Some(first) = new.first() {
                return Err(Refusal { text: not_placed(&first.text), handles: run::handles(&new) });
            }
        }
        let (right, others) = place::right_of(&now);
        let [width, height] = run.settings.sheet;
        let area = read::area(&run.objects).unwrap_or_default();
        let right = reader.right_end(&others, right.unwrap_or(area[2]), width).map_err(again)?;
        let origin = [right + width / 10.0, area[1]];
        let layers = reader.layers().map_err(again)?;
        let names = place::free_layers(&run.objects, &run.settings, &layers)
            .map_err(|shut| format!("Not placed. {shut} Then press Place again."))?;
        let placing = place::placing(&layout, &run.settings, &run.originals, &layers, &names, origin)
            .map_err(|error| format!("Not placed: {error}. Press Nest again."))?;
        let refused = write::would_refuse(host, &placing.changes).map_err(again)?;
        if let Some(first) = refused.first() {
            let handles = refused.iter().filter_map(|refused| placing.original(refused.index)).collect();
            let text = format!("Not placed: {}. Put that right, then press Nest again.", first.message);
            return Err(Refusal { text, handles });
        }
        let before = now.iter().filter_map(|object| object.handle.as_deref()).collect();
        let names = layers.into_iter().map(|layer| layer.name).collect();
        let handles = write::write(host, placing.changes.clone(), &before, &names).map_err(again)?;
        let traced = run::trace(&placing.trace(&layout, run, origin, &handles));
        let end = origin[0] + (layout.sheets - 1) as f64 * layout.sheet_step + width;
        // The parts stay in view: after UNDO the sheets' place is empty.
        let in_view = look_at(host, read::join(area, [origin[0], origin[1], end, origin[1] + height]));
        // Going there has emptied the selection, and the next nest starts from the same one.
        let _ = host.set_selection(&selected);
        run.placed = placing.sheet(&handles).map(|sheet| Placed { sheet: sheet.clone(), there: true, in_view });
        traced?;
        Ok(None)
    }

    /// Makes the panel show drawing `tab`, with what it has of it.
    fn turn_to(&self, host: &mut dyn HostApi, tab: u64) {
        let Some(sender) = host.plugin_request_sender() else { return };
        let mut state = self.shared.lock();
        state.leave();
        let known = state.drawings.contains_key(&tab);
        drop(state);
        // Asked with the state unlocked: the answers may wait until the drawing is in front.
        let unit = unit(host);
        let read = (!known).then(|| {
            let selected = selection(host);
            (selected_objects(host, &selected).unwrap_or_default(), selected)
        });
        let mut state = self.shared.lock();
        if let Some((objects, selected)) = read {
            let mut drawing = Drawing::new(unit, state.last.as_ref());
            drawing.form.look(&objects);
            (drawing.rows, drawing.selected) = (drawing.form.rows(&objects), selected);
            state.drawings.insert(tab, drawing);
        } else if let Some(drawing) = state.drawings.get_mut(&tab) {
            drawing.take_unit(unit);
        }
        state.show(&*sender, tab);
    }

    /// The selection of the drawing in the panel changed: its layers are listed anew.
    fn select(&self, host: &mut dyn HostApi, tab: u64, count: u64) {
        if self.shared.lock().shown != Some(tab) {
            return;
        }
        let selected = selection(host);
        // Nest may have been quicker, and it has looked at more. A selection changed again since is told, too.
        let known = self.shared.lock().drawings.get(&tab).is_some_and(|drawing| drawing.selected == selected);
        if known || selected.len() as u64 != count {
            return;
        }
        let Ok(objects) = selected_objects(host, &selected) else { return };
        let unit = unit(host);
        let mut rows = panel::rows(&objects);
        let Some(sender) = host.plugin_request_sender() else { return };
        let mut state = self.shared.lock();
        let Some(drawing) = state.drawings.get_mut(&tab) else { return };
        // What else lies near is found out when Nest is pressed. Until then the list keeps what it had.
        let others = drawing.rows.iter().filter(|row| !row.selected && !rows.iter().any(|new| new.layer == row.layer));
        let others: Vec<Row> = others.cloned().collect();
        rows.extend(others);
        drawing.take_unit(unit);
        drawing.form.look(&objects);
        (drawing.rows, drawing.selected, drawing.said) = (rows, selected, None);
        state.show(&*sender, tab);
    }

    /// The person changed a field of the panel.
    fn change(&self, host: &mut dyn HostApi, control: &str) {
        let (Ok(panel), Some(sender)) = (host.panel_snapshot(panel::ID), host.plugin_request_sender()) else { return };
        let mut state = self.shared.lock();
        // The values are those of the drawing that we have put in the panel, also when another is in front by now.
        let Some(tab) = state.shown else { return };
        let Some(drawing) = state.drawings.get_mut(&tab) else { return };
        let (before, asked) = (drawing.form.clone(), drawing.form.open(&drawing.rows));
        // A number half typed is asked for when it is needed.
        let _ = drawing.form.take(&panel, &drawing.rows);
        drawing.form.touched(control, &drawing.rows);
        if drawing.form == before {
            return;
        }
        // The answer to the last button was about the panel as it was then.
        drawing.said = None;
        if control == "unit" || drawing.form.open(&drawing.rows) != asked {
            state.show(&*sender, tab);
        } else {
            state.show_text(&*sender, tab);
        }
    }

    /// The edge of the first sheet that was placed in drawing `tab`.
    fn sheet(&self, tab: u64) -> Option<String> {
        let state = self.shared.lock();
        Some(state.drawings.get(&tab)?.run.as_ref()?.placed.as_ref()?.sheet.clone())
    }

    /// Something in drawing `tab` changed. `there`: whether the placed layout is in the drawing now, if that can have
    /// changed, as by UNDO or REDO.
    fn edited(&self, host: &mut dyn HostApi, tab: u64, there: Option<bool>) {
        let Some(sender) = host.plugin_request_sender() else { return };
        let unit = (host.tab_id() == tab).then(|| unit(host));
        let mut state = self.shared.lock();
        let shown = state.shown == Some(tab);
        let Some(drawing) = state.drawings.get_mut(&tab) else { return };
        let before = drawing.text();
        drawing.said = None;
        // UNITS changes the drawing, too.
        let new_unit = unit.is_some_and(|unit| drawing.take_unit(unit));
        if let Some(placed) = drawing.run.as_mut().and_then(|run| run.placed.as_mut()) {
            placed.there = there.unwrap_or(placed.there);
        }
        if new_unit && shown {
            state.show(&*sender, tab);
        } else if drawing.text() != before {
            state.show_text(&*sender, tab);
        }
    }
}

impl BuiltinPlugin for Nestbolt {
    fn manifest(&self) -> &'static PluginManifest {
        &MANIFEST
    }
    fn ribbon(&self) -> Box<dyn CadModule> {
        Box::new(Tab)
    }
    /// No type of the program's drawing library is used, so the plugin outlives a change of it.
    fn codec_free(&self) -> bool {
        true
    }
    fn declarations(&self) -> Option<&'static str> {
        Some(r#"{"capabilities":["drawing.write@1"]}"#)
    }

    fn on_load(&mut self, host: &mut dyn HostApi) {
        host.register_panel(Form::new(Unit::of(Some(4.0), None)).panel(&[]));
    }

    fn dispatch(&self, host: &mut dyn HostApi, command: &str) -> bool {
        let command = command.split_whitespace().next().unwrap_or_default().to_ascii_uppercase();
        if !["NEST", "NEST_RUN", "NEST_STOP", "NEST_PLACE"].contains(&command.as_str()) {
            return false;
        }
        let tab = host.tab_id();
        let mut state = self.shared.lock();
        let mut form = Ok(());
        if state.shown == Some(tab)
            && let Ok(panel) = host.panel_snapshot(panel::ID)
            && let Some(drawing) = state.drawings.get_mut(&tab)
        {
            form = drawing.form.take(&panel, &drawing.rows);
        }
        let said = match command.as_str() {
            "NEST" => Self::open(host, &mut state, tab),
            "NEST_RUN" => self.run(host, &mut state, tab, form),
            "NEST_STOP" => Self::stop(&mut state, tab),
            _ => Self::place(host, &mut state, tab),
        };
        let refused = said.is_err();
        let said = said.unwrap_or_else(|refusal| {
            if ["NEST_RUN", "NEST_PLACE"].contains(&command.as_str()) {
                refusal.trace();
            }
            Some(refusal.text)
        });
        if let Some(drawing) = state.drawings.get_mut(&tab) {
            drawing.said.clone_from(&said);
        }
        let text = said.or_else(|| state.drawings.get(&tab).map(Drawing::text)).unwrap_or_default();
        match refused {
            true => host.push_error(&text),
            false => host.push_info(&text),
        }
        if let (true, Some(sender)) = (state.shown == Some(tab), host.plugin_request_sender()) {
            state.show(&*sender, tab);
        }
        true
    }

    fn on_notification_with_host(&mut self, host: &mut dyn HostApi, _command: Option<u64>, told: HostNotification) {
        match told {
            HostNotification::PanelAction { panel_id, control_id, action, .. } if panel_id == panel::ID => {
                match (control_id.as_str(), action.as_str()) {
                    ("", "shown") => {
                        let tab = host.tab_id();
                        self.turn_to(host, tab);
                    }
                    ("", "hidden") => {
                        let mut state = self.shared.lock();
                        state.leave();
                        state.shown = None;
                    }
                    (control, "change") => self.change(host, control),
                    _ => {}
                }
            }
            HostNotification::TabActivated { tab_id } => {
                if self.shared.lock().shown.is_some_and(|shown| shown != tab_id) {
                    self.turn_to(host, tab_id);
                }
            }
            HostNotification::SelectionChangedDigest { tab_id, count, .. } => self.select(host, tab_id, count),
            HostNotification::DocumentChangedDelta { tab_id, added, deleted, full_refresh_required, .. } => {
                let Some(sheet) = self.sheet(tab_id) else { return self.edited(host, tab_id, None) };
                let has = |handles: &[Handle]| handles.iter().any(|handle| format!("{:X}", handle.value()) == sheet);
                let there = match full_refresh_required {
                    true => Reader::new(host).named(&[sheet]).ok().map(|found| !found.is_empty()),
                    false if has(&deleted) => Some(false),
                    false => has(&added).then_some(true),
                };
                self.edited(host, tab_id, there);
            }
            // Another drawing in the same tab: what was known of the one before is worth nothing.
            HostNotification::DocumentOpened { tab_id } => {
                let mut state = self.shared.lock();
                state.leave();
                state.drawings.remove(&tab_id);
                let shown = state.shown == Some(tab_id);
                drop(state);
                if shown {
                    self.turn_to(host, tab_id);
                }
            }
            HostNotification::DocumentTabClosed { tab_id } => {
                let mut state = self.shared.lock();
                state.leave();
                state.drawings.remove(&tab_id);
            }
            _ => {}
        }
    }
}

// The macro's entry points take raw pointers without being `unsafe`.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
mod export {
    ocs_plugin_api::export_plugin!(super::Nestbolt::default());
}
