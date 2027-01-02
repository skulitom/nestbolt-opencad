//! Selected drawing objects in, checked sheet layouts out.
//!
//! `prepare` finds the parts and proves each of them by itself, `search` places their copies with
//! the Nestbolt engine, and `transform` is the one rule by which an original becomes a copy.
use std::collections::BTreeMap;
use std::panic::catch_unwind;

mod around;
mod dxf;
mod guess;
mod loose;
pub mod model;
mod names;
mod parts;
mod place;
mod rims;
mod shape;

pub use guess::{Proposal, Question};
pub use model::*;
pub use names::shown;

/// The parts of a selection, each proved alone (see README, "What it refuses").
pub struct Prepared {
    pub parts: usize,
    /// What stays behind, as phrases: "layer NOTES (6 objects)".
    pub notes: Vec<Notice>,
    /// What the person should know although it stops nothing, as sentences for the closing line.
    pub warnings: Vec<Notice>,
    /// What the drawing was taken for, to be read before anything is placed: "32 parts, 118 holes,
    /// 40 marks. Largest part 420 x 297 mm with 4 holes."
    pub understood: String,
    settings: Settings,
    list: Vec<parts::Part>,
    /// How far the search's polygons may be from the curves, in mm.
    tolerance: f64,
}

impl Prepared {
    /// The handles of everything that goes with a part, counted from 0, in the drawing's order.
    pub fn members(&self, part: usize) -> impl Iterator<Item = &str> {
        self.list[part].members.iter().map(|m| m.handle.as_str())
    }
}

/// A first guess for the layers with something selected: `Cut` for one with a closed outline, `Mark`
/// for one with only open lines or texts, or whose name says so. A layer whose outlines go round
/// another layer's, or whose lines close to a ring inside an outline, is left out of the answer: it
/// may be a frame, a plate or marks, and `prepare` stops until the person has chosen.
pub fn guess_roles(objects: &[Object]) -> BTreeMap<String, Role> {
    guess::guess_roles(objects)
}

/// The same for a panel that asks: for each layer the guess or the question, and the outlines that
/// an answer is about. Only what is selected decides the guess. A layer with nothing selected and
/// one that begins with NEST_ are there for their outlines, as `Mark`.
pub fn proposals(objects: &[Object]) -> BTreeMap<String, Proposal> {
    guess::proposals(objects)
}

/// Finds the parts, says which object belongs to which, and stops with what the person has to put
/// right. `objects` is all of model space: what is not selected matters where it lies in a part.
pub fn prepare(objects: &[Object], settings: &Settings) -> Result<Prepared, Vec<Notice>> {
    let found = catch_unwind(|| parts::prepare(objects, settings));
    let found = found.unwrap_or_else(|_| Err(place::broken()))?;
    Ok(Prepared {
        parts: found.parts.len(),
        notes: found.notes,
        warnings: found.warnings,
        understood: found.understood,
        settings: settings.clone(),
        list: found.parts,
        tolerance: found.tolerance,
    })
}

/// Searches for `settings.seconds`. `progress` gets the seconds left and the best checked layout so
/// far, about once a second and at every better one. With a first layout slow to come the search
/// may run some seconds over; `progress` then says 0.
pub fn search(
    prepared: &Prepared,
    progress: &mut dyn FnMut(f64, Option<&Layout>),
) -> Result<Layout, Vec<Notice>> {
    place::search(prepared, progress)
}

/// The shape turned about the origin and then moved; an arc stays an arc.
/// `None` for an `Unsupported` one, and for a turn or shift that is no number.
pub fn transform(shape: &Geometry, turn_deg: f64, shift: [f64; 2]) -> Option<Geometry> {
    shape::transform(shape, turn_deg, shift)
}

/// The check that every layout of `search` has passed, for shapes that `written` gives by copy and
/// handle: every copy whole and counted, every member its original turned and moved, the outlines
/// rebuilt from them inside the margin and the gap apart.
pub fn check(
    prepared: &Prepared,
    layout: &Layout,
    written: &dyn Fn(&Copy, &str) -> Option<Geometry>,
) -> Result<(), Notice> {
    place::check(prepared, layout, written)
}
