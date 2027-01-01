//! Which objects make which part, and what has to be put right first.
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use nestbolt_core::curves::contains;
use nestbolt_validator::Polygon;

use crate::dxf;
use crate::loose::Inner;
use crate::names::{says_dimension, says_mark, says_pocket, shown};
use crate::rims::{self, GAPS, chains, closed_path};
use crate::shape::{Curve, JOIN, Lies, P, area, curve, far, kind, lies, middle_of, moved_by, same};
use crate::{Geometry, Notice, Object, Role, Settings};

/// How far the search's polygons may be from the curves, in mm. The engine takes 10,000 points
/// for a part; one with more is tried again more coarsely, and the gap grows with it.
const TOLERANCES: [f64; 3] = [0.005, 0.02, 0.08];

/// This near to an outline, in mm, is on it: drawings are rounded, and no cut is that thin.
pub const BAND: f64 = 0.05;

/// The most copies that the engine takes in one job.
const MOST: usize = nestbolt_validator::job::MAX_COPIES as usize;

/// The holes that other parts may go into, the largest first. The engine and its validator compare
/// every two holes of a part each time they look at a copy, and 200 of them made that a second.
const OPEN_HOLES: usize = 16;

/// How many holes and points of a part are read at once: the importer compares its holes in the
/// same way, and takes 10,000 points. Two holes that touch are found before.
const BATCH: (usize, usize) = (8, 9_000);

pub struct Member {
    pub handle: String,
    pub shape: Geometry,
}

pub struct Part {
    /// In mm, relative to `origin`, with the holes that another part may go into. Every other
    /// hole counts as material.
    pub polygon: Polygon,
    /// In drawing units.
    pub origin: P,
    /// In the order of the drawing.
    pub members: Vec<Member>,
    /// The members of each ring of the polygon, the outer one first.
    pub rings: Vec<Vec<usize>>,
    /// The handles of its outer outline.
    pub outline: Vec<String>,
    /// Width and height as drawn, in drawing units.
    pub size: P,
}

pub struct Parts {
    pub parts: Vec<Part>,
    pub tolerance: f64,
    pub notes: Vec<Notice>,
    pub warnings: Vec<Notice>,
    pub understood: String,
}

pub fn notice(text: impl Into<String>) -> Notice {
    Notice {
        text: text.into(),
        handles: vec![],
    }
}

/// A length for reading, without a tail of digits.
pub fn number(value: f64) -> String {
    // Four digits after the point, or as many as a small number needs.
    let small = 1.0 - value.abs().max(1e-9).log10().floor();
    let text = format!("{value:.*}", small.max(4.0) as usize);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// The drawing's unit after a number, by the names that the panel uses.
pub fn unit_name(unit_mm: f64) -> &'static str {
    let names = [
        (1.0, " mm"),
        (10.0, " cm"),
        (100.0, " dm"),
        (1000.0, " m"),
        (25.4, " inches"),
        (304.8, " feet"),
        (914.4, " yards"),
    ];
    let same = |(mm, _): &&(f64, &str)| (mm - unit_mm).abs() < 1e-9 * mm;
    names.iter().find(same).map_or("", |(_, name)| name)
}

pub fn is_result(layer: &str) -> bool {
    let start = layer.get(..5);
    start.is_some_and(|s| s.eq_ignore_ascii_case("NEST_"))
}

fn wrong_settings(s: &Settings) -> Vec<Notice> {
    let mut wrong = vec![];
    let mut need = |sound: bool, text: &str| {
        if !sound {
            wrong.push(notice(text));
        }
    };
    let size = |v: f64| v.is_finite() && v > 0.0;
    let known = size(s.unit_mm);
    need(known, "The drawing's unit must be known, in mm.");
    let sheet = s.sheet.iter().all(|v| size(*v) && v * s.unit_mm <= 1e6);
    need(
        sheet,
        "The sheet's width and height must be more than 0 and at most 1 km.",
    );
    let zero_or_more = |v: f64| v.is_finite() && v >= 0.0;
    need(
        zero_or_more(s.gap) && s.gap * s.unit_mm <= 1e6,
        "The gap must be 0 or more.",
    );
    need(zero_or_more(s.margin), "The margin must be 0 or more.");
    let least = s.sheet[0].min(s.sheet[1]);
    let room = !(sheet && zero_or_more(s.margin)) || 2.0 * s.margin < least;
    need(room, "The margin leaves nothing of the sheet.");
    need(s.copies > 0, "The number of copies must be at least 1.");
    need(
        s.seconds > 0.0 && s.seconds <= 300.0,
        "The time must be more than 0 and at most 300 seconds.",
    );
    wrong
}

/// Something wrong with the outlines.
pub struct Trouble {
    pub notice: Notice,
    /// Fewer points for each curve may mend it.
    pub detail: bool,
    /// Every other refusal misleads while this one stands.
    pub first: bool,
}

#[derive(Clone)]
pub struct Loop {
    pub objects: Vec<usize>,
    /// As drawn, and as the engine sees it: one that touches itself is filled in there.
    drawn: Vec<P>,
    pub ring: Vec<P>,
    filled: bool,
    pub area: f64,
    pub bounds: [f64; 4],
}

impl Loop {
    pub fn inner(&self) -> Inner<'_> {
        Inner {
            ring: &self.ring,
            bounds: self.bounds,
        }
    }
}

/// Outlines, each with the smallest one that holds it.
pub struct Nested {
    pub loops: Vec<Loop>,
    pub parent: Vec<Option<usize>>,
}

/// A part while its members are still being looked for.
pub struct Found {
    pub outer: Loop,
    holes: Vec<Loop>,
    pub others: Vec<usize>,
}

impl Found {
    pub fn cut(&self) -> impl Iterator<Item = usize> {
        let holes = self.holes.iter().flat_map(|h| &h.objects);
        self.outer.objects.iter().chain(holes).copied()
    }

    /// Whether it looks like a hole, as far as what is cut in it tells: a countersink or a cup has a
    /// hole in its middle, and a figure 8 or an opening with pieces drawn in it has large ones. The
    /// holes of a plate are small and lie anywhere.
    pub fn may_be_a_hole(&self) -> bool {
        match &self.holes[..] {
            [] => true,
            [hole] => {
                let middle = |[x0, y0, x1, y1]: [f64; 4]| [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
                let [x0, y0, x1, y1] = self.outer.bounds;
                let off = far(middle(hole.bounds), middle(self.outer.bounds));
                hole.area > 0.05 * self.outer.area || off < 0.02 * far([x0, y0], [x1, y1])
            }
            holes => holes.iter().map(|h| h.area).sum::<f64>() > 0.05 * self.outer.area,
        }
    }
}

pub fn apart(a: [f64; 4], b: [f64; 4], band: f64) -> bool {
    a[0] > b[2] + band || b[0] > a[2] + band || a[1] > b[3] + band || b[1] > a[3] + band
}

/// Two outlines that are one line, to `band`.
fn coincide(a: &[P], b: &[P], band: f64) -> bool {
    let on = |a: &[P], b: &[P]| {
        let l = lies(&closed_path(a), b, band);
        !l.inside && !l.outside
    };
    on(a, b) && on(b, a)
}

/// Why something inside a part can't stay unsaid.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    NotSelected,
    Across,
    Unreadable,
    Result,
}

pub struct Drawing<'a> {
    pub objects: &'a [Object],
    pub settings: &'a Settings,
    /// A place among the parts, in drawing units, that everything here is computed from.
    origin: P,
    /// The objects as seen from there; `None` for what can't be read.
    shapes: Vec<Option<Geometry>>,
    /// The same as lines, in mm.
    pub curves: Vec<Option<Curve>>,
    /// The open cut lines that go round something together.
    open: OnceCell<BTreeSet<usize>>,
    /// The layers that have an outline to cut, and not just dimensions.
    outlined: OnceCell<BTreeSet<String>>,
}

pub fn prepare(objects: &[Object], settings: &Settings) -> Result<Parts, Vec<Notice>> {
    let wrong = wrong_settings(settings);
    if !wrong.is_empty() {
        return Err(wrong);
    }
    let mut handles = BTreeSet::new();
    if let Some(o) = objects.iter().find(|o| !handles.insert(&o.handle)) {
        let text = format!("Two objects have the same handle {}.", o.handle);
        return Err(vec![Notice {
            text: format!("{text} Save the drawing, open it again and repeat."),
            handles: vec![o.handle.clone()],
        }]);
    }
    let cut = |o: &&Object| o.selected && settings.roles.get(&o.layer) == Some(&Role::Cut);
    let origin = middle_of(objects.iter().filter(cut).map(|o| &o.geometry));
    let shapes: Vec<Option<Geometry>> = (objects.iter())
        .map(|o| moved_by(&o.geometry, origin))
        .collect();
    let line = |g: &Option<Geometry>| curve(g.as_ref()?, settings.unit_mm, TOLERANCES[0]);
    let drawing = Drawing {
        objects,
        settings,
        origin,
        curves: shapes.iter().map(line).collect(),
        shapes,
        open: OnceCell::new(),
        outlined: OnceCell::new(),
    };
    drawing.prepare()
}

impl Drawing<'_> {
    fn prepare(&self) -> Result<Parts, Vec<Notice>> {
        let cut: Vec<usize> = (0..self.objects.len())
            .filter(|&i| self.is_cut(i))
            .collect();
        let undecided = self.undecided();
        if !undecided.is_empty() {
            return Err(undecided);
        }
        if cut.is_empty() {
            return Err(vec![self.nothing()]);
        }
        let twice = self.drawn_twice(&cut);
        let once: Vec<usize> = (cut.into_iter())
            .filter(|i| !twice.contains_key(i))
            .collect();
        let (chains, forks) = self.chains(&once, &twice);
        let mut detail = vec![];
        for tolerance in TOLERANCES {
            match self.outlines(&chains, tolerance) {
                Ok(found) if forks.is_empty() => {
                    return self.whole(found, &twice, tolerance);
                }
                Ok(_) => return Err(forks),
                Err(troubles) => {
                    let first = troubles.iter().any(|t| t.first);
                    let all = troubles.iter().all(|t| t.detail);
                    let notices = troubles.into_iter().map(|t| t.notice);
                    if first {
                        return Err(notices.collect());
                    }
                    let mixed = self.mixed_rings(|r| r.iter().any(|&i| self.is_cut(i)));
                    detail = mixed
                        .into_iter()
                        .chain(forks.clone())
                        .chain(notices)
                        .collect();
                    if !all {
                        break;
                    }
                }
            }
        }
        Err(detail)
    }

    /// The proved outlines with everything that goes along, and what is to be said about the rest.
    fn whole(
        &self,
        mut found: Vec<Found>,
        twice: &BTreeMap<usize, usize>,
        tolerance: f64,
    ) -> Result<Parts, Vec<Notice>> {
        let band = BAND + tolerance;
        let (mut notes, wrong, inside) = self.passengers(&mut found, twice, tolerance);
        // Before what else is wrong, which misleads while an outline is taken for something else.
        let mut warnings = self.enclosed(&found, twice, &inside, band)?;
        let mut understood = self.understood(&found);
        for left_out in &warnings {
            understood += &format!(" {}", left_out.text);
        }
        if !wrong.is_empty() {
            return Err(wrong);
        }
        warnings.extend(self.long_texts(&found, band));
        if let Some(note) = self.repeated(twice) {
            notes.insert(0, note);
        }
        self.accounted(&found, &notes)?;
        let copies = found.len() * self.settings.copies as usize;
        if copies > MOST {
            return Err(vec![notice(format!(
                "{copies} copies are too many: {MOST} at most in one nest."
            ))]);
        }
        let least = found.iter().map(|f| f.outer.area).fold(f64::MAX, f64::min);
        Ok(Parts {
            parts: found.iter().map(|f| self.part(f, least, band)).collect(),
            understood,
            tolerance,
            notes,
            warnings,
        })
    }

    /// What the drawing was taken for, for the person to compare with what is meant.
    fn understood(&self, found: &[Found]) -> String {
        let holes: usize = found.iter().map(|f| f.holes.len()).sum();
        let marks: usize = found.iter().map(|f| f.others.len()).sum();
        let largest = found
            .iter()
            .max_by(|a, b| a.outer.area.total_cmp(&b.outer.area));
        let Some(Found {
            outer, holes: own, ..
        }) = largest
        else {
            return String::new();
        };
        let [x0, y0, x1, y1] = outer.bounds.map(|v| v / self.settings.unit_mm);
        // To a tenth of a millimetre.
        let steps = 10.0 * 10_f64.powf(self.settings.unit_mm.log10().ceil());
        let round = |v: f64| number((v * steps).round() / steps);
        format!(
            "{}, {}, {}. Largest part {} x {}{} with {}.",
            plural(found.len(), "part"),
            plural(holes, "hole"),
            plural(marks, "mark"),
            round(x1 - x0),
            round(y1 - y0),
            unit_name(self.settings.unit_mm),
            plural(own.len(), "hole"),
        )
    }

    /// The last net under all of the above: what is selected goes along once, or it is named once.
    fn accounted(&self, found: &[Found], notes: &[Notice]) -> Result<(), Vec<Notice>> {
        let mut times: BTreeMap<&str, usize> = BTreeMap::new();
        for i in going(found) {
            *times.entry(&self.objects[i].handle).or_default() += 1;
        }
        for handle in notes.iter().flat_map(|n| &n.handles) {
            *times.entry(handle).or_default() += 1;
        }
        let once = |i: &usize| times.get(self.objects[*i].handle.as_str()) == Some(&1);
        let selected = (0..self.objects.len()).filter(|&i| self.objects[i].selected);
        let lost: Vec<usize> = selected.filter(|i| !once(i)).collect();
        if lost.is_empty() {
            return Ok(());
        }
        let text = format!("It can't be told where {} belongs.", self.names(&lost));
        let text = format!("{text} This is a mistake in the plugin.");
        Err(vec![self.about(&lost, text)])
    }

    pub fn role(&self, i: usize) -> Option<Role> {
        self.settings.roles.get(&self.objects[i].layer).copied()
    }

    /// Selected, on a Cut layer, and a line that a machine can follow.
    pub fn is_cut(&self, i: usize) -> bool {
        let o = &self.objects[i];
        o.selected
            && !is_result(&o.layer)
            && self.role(i) == Some(Role::Cut)
            && !matches!(o.geometry, Geometry::Text { .. })
            && self.curves[i].as_ref().is_some_and(|c| !c.is_dot())
    }

    pub fn name(&self, i: usize) -> String {
        let o = &self.objects[i];
        format!("{} {}", kind(&o.geometry), o.handle)
    }

    /// "circle 2F4 and line 3A on layer CUT", and five of them at most.
    pub fn names(&self, objects: &[usize]) -> String {
        let names = list(objects.iter().map(|&i| self.name(i)));
        format!("{names} on {}", self.layers(objects))
    }

    pub fn layers(&self, objects: &[usize]) -> String {
        let layers = objects.iter().map(|&i| self.objects[i].layer.as_str());
        let layers: BTreeSet<&str> = layers.collect();
        let more = if layers.len() == 1 { "" } else { "s" };
        let layers = list(layers.into_iter().map(|l| shown(l).to_owned()));
        format!("layer{more} {layers}")
    }

    /// The layer of all these objects, if it has none of those that are needed besides: only then
    /// may its role be changed for them. For a text.
    pub fn own_layer(&self, objects: &[usize], needed: &BTreeSet<usize>) -> Option<&str> {
        let layer = &self.objects[objects[0]].layer;
        let mut others = needed.iter().filter(|i| !objects.contains(i));
        let one = objects.iter().all(|&i| &self.objects[i].layer == layer);
        (one && !others.any(|&i| &self.objects[i].layer == layer)).then_some(shown(layer))
    }

    /// How to leave objects behind.
    pub fn leave(&self, objects: &[usize], needed: &BTreeSet<usize>) -> String {
        self.own_layer(objects, needed).map_or_else(
            || "move it to a layer of its own and leave that out".into(),
            |layer| format!("set {layer} to Leave out"),
        )
    }

    /// The same for what may be the drawing's frame.
    pub fn leave_frame(&self, outline: &[usize], needed: &BTreeSet<usize>) -> String {
        format!("The drawing's frame: {}.", self.leave(outline, needed))
    }

    pub fn about(&self, objects: &[usize], text: String) -> Notice {
        let handles = objects.iter().map(|&i| self.objects[i].handle.clone());
        Notice {
            text,
            handles: handles.collect(),
        }
    }

    fn place(&self, p: P) -> String {
        let at = [0, 1].map(|n| p[n] / self.settings.unit_mm + self.origin[n]);
        let [x, y] = at.map(number);
        format!("({x}, {y})")
    }

    fn nothing(&self) -> Notice {
        let mut selected = (0..self.objects.len())
            .filter(|&i| self.objects[i].selected && !is_result(&self.objects[i].layer))
            .peekable();
        if selected.peek().is_none() {
            return notice("Nothing is selected: select the parts to nest first.");
        }
        let strange: Vec<usize> = selected.filter(|&i| self.curves[i].is_none()).collect();
        if strange.is_empty() {
            return notice(
                "No selected line is on a Cut layer: set the layer of the outlines to Cut.",
            );
        }
        let names = self.names(&strange);
        let text = format!("There is no outline to cut, and {names} can't be read.");
        self.about(
            &strange,
            format!("{text} Explode or redraw what is a part."),
        )
    }

    /// Objects that lie on an earlier one, and that one.
    fn drawn_twice(&self, cut: &[usize]) -> BTreeMap<usize, usize> {
        let of = |i: usize| self.curves[i].as_ref().expect("a cut has a curve");
        let mut by_left = cut.to_vec();
        by_left.sort_by(|&a, &b| of(a).bounds[0].total_cmp(&of(b).bounds[0]));
        let mut twice: BTreeMap<usize, usize> = BTreeMap::new();
        for (n, &a) in by_left.iter().enumerate() {
            let reach = of(a).bounds[0] + 4.0 * JOIN;
            let near = by_left[n + 1..].iter();
            for &b in near.take_while(|&&b| of(b).bounds[0] <= reach) {
                if same(of(a), of(b)) {
                    let first = twice.entry(a.max(b)).or_insert(a.min(b));
                    *first = a.min(b).min(*first);
                }
            }
        }
        twice
    }

    fn repeated(&self, twice: &BTreeMap<usize, usize>) -> Option<Notice> {
        let again: Vec<usize> = twice.keys().copied().collect();
        let name = |(&i, &first): (&usize, &usize)| {
            format!("{} (as {})", self.name(i), self.objects[first].handle)
        };
        let text = format!("drawn twice: {}", list(twice.iter().map(name)));
        (!again.is_empty()).then(|| self.about(&again, text))
    }

    /// The objects of each outline, those that lead from one to the next, and what is wrong where
    /// more than two of them meet.
    fn chains(
        &self,
        cut: &[usize],
        twice: &BTreeMap<usize, usize>,
    ) -> (Vec<Vec<usize>>, Vec<Notice>) {
        let of = |i: usize| self.curves[i].as_ref().expect("a cut has a curve");
        let (closed, open): (Vec<usize>, Vec<usize>) = cut.iter().partition(|&&i| of(i).closed);
        let curves: Vec<&Curve> = open.iter().map(|&i| of(i)).collect();
        let lines = chains(&curves, JOIN);
        let mut whole: Vec<Vec<usize>> = closed.into_iter().map(|i| vec![i]).collect();
        let mut wrong = vec![];
        for chain in &lines.chains {
            let busy = |n: usize| lines.ends[n].map(|p| lines.meeting(p) > 2);
            let forks: Vec<usize> = (chain.iter().copied())
                .filter(|&n| busy(n).contains(&true))
                .collect();
            let Some(&first) = forks.first() else {
                whole.push(chain.iter().map(|&n| open[n]).collect());
                continue;
            };
            let shared: Vec<usize> = (forks.iter().copied())
                .filter(|&n| busy(n) == [true, true])
                .collect();
            let about = if shared.is_empty() { &forks } else { &shared };
            let mut objects: Vec<usize> = about.iter().map(|&n| open[n]).collect();
            let again = twice.iter().filter(|(_, first)| objects.contains(first));
            let again: Vec<usize> = again.map(|(i, _)| *i).collect();
            objects.extend(again);
            objects.sort_unstable();
            let end = usize::from(!busy(first)[0]);
            let at = self.place(curves[first].ends()[end]);
            let names = self.names(&objects);
            let text = if shared.is_empty() {
                format!(
                    "More than two lines meet at {at}: {names}. It can't be told which of them make one outline."
                )
            } else {
                format!("Two outlines share {names}. It can't be told which part it belongs to.")
            };
            let text = match self.dimensions_away(objects[0]) {
                Some(way) => format!("{text} A part: draw its outline whole and by itself. {way}"),
                None => format!("{text} Draw each part's outline whole and by itself."),
            };
            wrong.push(self.about(&objects, text));
        }
        whole.sort_unstable();
        (whole, wrong)
    }

    fn read(&self, objects: &[usize], tolerance: f64) -> Result<dxf::Read, Trouble> {
        let shapes: Vec<&Geometry> = (objects.iter())
            .filter_map(|&i| self.shapes[i].as_ref())
            .collect();
        let bounds = |i: &usize| self.curves[*i].as_ref().expect("a cut has a curve").bounds;
        let corner = |n: usize| {
            objects
                .iter()
                .map(|i| bounds(i)[n])
                .fold(f64::MAX, f64::min)
        };
        let origin = [corner(0), corner(1)];
        dxf::read(&shapes, self.settings.unit_mm, origin, tolerance).map_err(|why| {
            let text = format!("{} can't be cut as drawn ({why}).", self.names(objects));
            let text = format!("{text} Redraw it as a polyline or with arcs.");
            self.trouble(objects, text)
        })
    }

    pub fn trouble(&self, objects: &[usize], text: String) -> Trouble {
        Trouble {
            notice: self.about(objects, text),
            detail: false,
            first: false,
        }
    }

    /// Where dimensions have to go that are on a Cut layer, if its name says that there are any.
    fn dimensions_away(&self, i: usize) -> Option<String> {
        let layer = &self.objects[i].layer;
        let outlined = || {
            let dimensions = self.dimensions();
            let outlines =
                (0..self.objects.len()).filter(|i| self.is_cut(*i) && !dimensions.contains(i));
            outlines.map(|i| self.objects[i].layer.clone()).collect()
        };
        says_dimension(layer).then(|| {
            if self.outlined.get_or_init(outlined).contains(layer) {
                "Dimensions: move them to a layer of their own and leave that out.".into()
            } else {
                format!("Dimensions: set {} to Leave out.", shown(layer))
            }
        })
    }

    /// What to do about cut lines that don't close. Never to make marks of what may be an outline:
    /// its holes would be nested without it.
    fn close(&self, chain: &[usize]) -> String {
        if let Some(way) = self.dimensions_away(chain[0]) {
            return format!("A part: close it. {way}");
        }
        let is_open =
            |i: &usize| self.is_cut(*i) && self.curves[*i].as_ref().is_some_and(|c| !c.closed);
        let round = self.open.get_or_init(|| {
            let lines: Vec<(usize, &Curve)> = (0..self.objects.len())
                .filter(is_open)
                .filter_map(|i| Some((i, self.curves[i].as_ref()?)))
                .collect();
            let round = rims::rims(&lines, &GAPS, 0.5);
            round.into_iter().flat_map(|r| r.objects).collect()
        });
        let straight = |&i: &usize| self.curves[i].as_ref().is_some_and(|c| c.points.len() == 2);
        let lone = chain.len() == 1 && chain.iter().all(straight);
        if !lone || round.contains(&chain[0]) {
            return "Close it.".into();
        }
        // An outline on the same layer must not become a mark with it.
        let layer = &self.objects[chain[0]].layer;
        let outline = |i: usize| &self.objects[i].layer == layer && self.is_cut(i) && !is_open(&i);
        let mark =
            if says_mark(layer) || says_pocket(layer) || !(0..self.objects.len()).any(outline) {
                format!("set {} to Mark", shown(layer))
            } else {
                "move it to a layer of its own and set that to Mark".into()
            };
        format!("A bend line or mark: {mark}. A cut: close it.")
    }

    /// The outline that one chain makes by itself.
    fn closed_loop(&self, chain: &[usize], tolerance: f64) -> Result<Loop, Trouble> {
        let mut read = self.read(chain, tolerance)?;
        let names = self.names(chain);
        if let Some(&[a, b]) = read.open.first() {
            let ends = |i: &usize| self.curves[*i].as_ref().map(Curve::ends);
            let near = |p: P, i: &usize| {
                let ends = ends(i).into_iter().flatten();
                ends.map(|e| far(p, e)).fold(f64::MAX, f64::min)
            };
            let nearest = |p: P| {
                let by = |x: &&usize, y: &&usize| near(p, x).total_cmp(&near(p, y));
                *chain.iter().min_by(by).expect("a chain has objects")
            };
            let mut at_ends = vec![nearest(a), nearest(b)];
            at_ends.sort_unstable();
            at_ends.dedup();
            let gap = number(far(a, b) / self.settings.unit_mm);
            let unit = unit_name(self.settings.unit_mm);
            let (a, b, names) = (self.place(a), self.place(b), self.names(&at_ends));
            return Err(self.trouble(
                &at_ends,
                format!(
                    "An outline is open at {names}: its ends {a} and {b} are {gap}{unit} apart. {}",
                    self.close(chain)
                ),
            ));
        }
        // Two halves drawn opposite ways round, as in a figure of eight, cancel out in the area.
        let eight = |o: &dxf::Outline| area(&o.outer) < 0.95 * area(&o.polygon.outer);
        let crossing = read.crossing.first().copied();
        let crossing = crossing.or_else(|| read.outlines.iter().any(eight).then_some(None));
        if let Some(at) = crossing {
            let place = at.map_or(String::new(), |p| format!(" at {}", self.place(p)));
            let text = format!(
                "An outline crosses or touches itself{place}, or has too many points: {names}."
            );
            return Err(Trouble {
                detail: at.is_none(),
                ..self.trouble(chain, text)
            });
        }
        match (read.outlines.pop(), read.outlines.is_empty()) {
            (Some(o), true) if o.holes.is_empty() => {
                let [x, y] = read.origin;
                let ring = o.polygon.outer.iter().map(|p| [p[0] + x, p[1] + y]);
                let ring: Vec<P> = ring.collect();
                // The importer drops a spike, a line out and back; the copy would still have it.
                let sticks_out = |i: &usize| {
                    let points = &self.curves[*i].as_ref().expect("a cut has a curve").points;
                    lies(points, &ring, 2.0 * tolerance + JOIN).outside
                };
                let spikes: Vec<usize> = chain.iter().copied().filter(sticks_out).collect();
                if !spikes.is_empty() {
                    let names = self.names(&spikes);
                    return Err(self.trouble(
                        &spikes,
                        format!("An outline has a piece that runs out of it and back: {names}. Delete that piece."),
                    ));
                }
                Ok(Loop {
                    objects: chain.to_vec(),
                    drawn: o.outer,
                    area: area(&ring),
                    bounds: nestbolt_core::curves::bounds(&ring),
                    ring,
                    filled: read.filled,
                })
            }
            _ => Err(self.trouble(
                chain,
                format!("{names} enclose nothing that can be cut out."),
            )),
        }
    }

    fn outlines(&self, chains: &[Vec<usize>], tolerance: f64) -> Result<Vec<Found>, Vec<Trouble>> {
        let (mut loops, mut troubles) = (vec![], vec![]);
        for chain in chains {
            match self.closed_loop(chain, tolerance) {
                Ok(found) => loops.push(found),
                Err(trouble) => troubles.push(trouble),
            }
        }
        let band = BAND + tolerance;
        let (nested, touching) = self.nested(loops, band, &mut troubles);
        let deep = self.too_deep(&nested);
        if !deep.is_empty() {
            return Err(deep);
        }
        let not_closed = self.not_closed(chains, &nested, band);
        if !not_closed.is_empty() {
            return Err(not_closed);
        }
        if !troubles.is_empty() {
            return Err(troubles);
        }
        // What lies in no other outline is a part, and the rest are holes.
        let Nested { loops, parent } = &nested;
        let mut order: Vec<usize> = (0..loops.len()).filter(|&i| parent[i].is_none()).collect();
        order.sort_by_key(|&i| loops[i].objects[0]);
        let owner = |i: usize| parent[i].unwrap_or(i);
        for (i, j) in touching {
            if owner(i) == owner(j) {
                let part = order.iter().position(|&o| o == owner(i)).unwrap_or(0) + 1;
                let objects = both(&loops[i], &loops[j]);
                let names = self.names(&objects);
                let way = if owner(j) == j {
                    "Redraw the two as one outline, or move the hole inwards."
                } else {
                    "Join the holes, or move them apart inside the part."
                };
                let text = format!("Part {part}: a hole touches another cut: {names}. {way}");
                troubles.push(self.trouble(&objects, text));
            }
        }
        if !troubles.is_empty() {
            return Err(troubles);
        }
        let mut found = vec![];
        for (n, &i) in order.iter().enumerate() {
            let part = Found {
                outer: loops[i].clone(),
                holes: (0..loops.len())
                    .filter(|&h| parent[h] == Some(i))
                    .map(|h| loops[h].clone())
                    .collect(),
                others: vec![],
            };
            match self.prove(n, &part, tolerance) {
                Ok(()) => found.push(part),
                Err(trouble) => troubles.push(trouble),
            }
        }
        if troubles.is_empty() {
            Ok(found)
        } else {
            Err(troubles)
        }
    }

    /// The smallest outline round each one, and the pairs that touch.
    fn nested(
        &self,
        loops: Vec<Loop>,
        band: f64,
        troubles: &mut Vec<Trouble>,
    ) -> (Nested, Vec<(usize, usize)>) {
        let mut parent: Vec<Option<usize>> = vec![None; loops.len()];
        let mut touching = vec![];
        for (i, a) in loops.iter().enumerate() {
            let path = closed_path(&a.ring);
            for (j, b) in loops.iter().enumerate() {
                let smaller = (a.area, i) < (b.area, j);
                if !smaller || apart(a.bounds, b.bounds, band) {
                    continue;
                }
                let Lies {
                    inside,
                    on,
                    outside,
                } = lies(&path, &b.ring, band);
                if inside == outside {
                    let objects = both(a, b);
                    let names = self.names(&objects);
                    let text = if inside {
                        format!(
                            "Two outlines cross each other: {names}. One part: redraw the two as one outline. Two parts: draw them clear of each other."
                        )
                    } else {
                        format!("The same outline is drawn twice: {names}. Delete one of the two.")
                    };
                    troubles.push(self.trouble(&objects, text));
                    continue;
                }
                if on {
                    touching.push((i, j));
                }
                let nearer = parent[i].is_none_or(|p| (b.area, j) < (loops[p].area, p));
                if inside && nearer {
                    parent[i] = Some(j);
                }
            }
        }
        (Nested { loops, parent }, touching)
    }

    /// The objects of a part, read alone, must make this very outline and these holes.
    fn prove(&self, n: usize, part: &Found, tolerance: f64) -> Result<(), Trouble> {
        let mut batches: Vec<(Vec<&Loop>, usize)> = vec![(vec![], part.outer.drawn.len())];
        for hole in &part.holes {
            let (batch, points) = batches.last_mut().expect("there is always one");
            let more = *points + hole.drawn.len();
            if !batch.is_empty() && (batch.len() == BATCH.0 || more > BATCH.1) {
                let points = part.outer.drawn.len() + hole.drawn.len();
                batches.push((vec![hole], points));
            } else {
                batch.push(hole);
                *points = more;
            }
        }
        for (holes, _) in batches {
            let mut cut = part.outer.objects.clone();
            cut.extend(holes.iter().flat_map(|h| &h.objects));
            cut.sort_unstable();
            let read = self.read(&cut, tolerance)?;
            if !comes_out(&read, &part.outer, holes, 2.0 * tolerance + 1e-3) {
                let text = format!(
                    "Part {}: its outline and holes don't come out the same when they are read alone, or have too many points together: {}.",
                    n + 1,
                    self.names(&cut)
                );
                return Err(Trouble {
                    detail: read.crossing.first().is_some_and(Option::is_none),
                    ..self.trouble(&cut, text)
                });
            }
        }
        Ok(())
    }

    /// Gives every other object to the part it lies on, or says why it can't go along.
    fn passengers(
        &self,
        parts: &mut [Found],
        twice: &BTreeMap<usize, usize>,
        tolerance: f64,
    ) -> (Vec<Notice>, Vec<Notice>, BTreeSet<usize>) {
        let mut done: BTreeSet<usize> = twice.keys().copied().collect();
        done.extend(parts.iter().flat_map(Found::cut));
        let mut wrong: BTreeMap<(usize, Reason), Vec<usize>> = BTreeMap::new();
        let (mut results, mut lost, mut inside) = (vec![], vec![], BTreeSet::new());
        let mut layers: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        // By kind: what lies outside, and what is only ever named.
        let mut outside: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut unread: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, o) in self.objects.iter().enumerate() {
            if done.contains(&i) {
                continue;
            }
            let curve = self.curves[i].as_ref();
            let bounds = curve.map(|c| c.bounds).or_else(|| self.rough(i));
            let at = self.whereabouts(parts, curve, bounds, BAND + tolerance);
            let role = self.role(i);
            let result = is_result(&o.layer);
            let blocks = !matches!(
                o.geometry,
                Geometry::Unsupported {
                    blocks_nest: false,
                    ..
                }
            );
            let reason = if role == Some(Role::LeaveOut) || !blocks {
                None
            } else if curve.is_none() {
                if bounds.is_none() {
                    lost.push(i);
                    continue;
                }
                (at.enters).map(|p| {
                    (
                        p,
                        if result {
                            Reason::Result
                        } else {
                            Reason::Unreadable
                        },
                    )
                })
            } else if result {
                at.enters.map(|p| (p, Reason::Result))
            } else if let Some(p) = at.crosses {
                Some((p, Reason::Across))
            } else if !o.selected {
                at.enters.map(|p| (p, Reason::NotSelected))
            } else {
                None
            };
            if at.enters.is_some() {
                inside.insert(i);
            }
            if let Some(reason) = reason {
                wrong.entry(reason).or_default().push(i);
            } else if !(o.selected || at.enters.is_some() || !blocks && at.round) {
                // Beside the parts, and nobody asked for it.
            } else if result && at.enters.is_none() {
                results.push(i);
            } else if !blocks {
                unread.entry(kind(&o.geometry)).or_default().push(i);
            } else if matches!(role, None | Some(Role::LeaveOut)) {
                layers.entry(&o.layer).or_default().push(i);
            } else if curve.is_none() {
                unread.entry(kind(&o.geometry)).or_default().push(i);
            } else if let Some(p) = at.holder {
                parts[p].others.push(i);
            } else {
                outside.entry(kind(&o.geometry)).or_default().push(i);
            }
        }
        // A hole that nobody has selected is not for leaving out with anything else, nor is one of
        // lines and arcs.
        let lines: Vec<(usize, &Curve)> = (inside.iter())
            .filter(|&&i| !says_mark(&self.objects[i].layer))
            .filter_map(|&i| Some((i, self.curves[i].as_ref()?)))
            .collect();
        let rings = rims::ringed(&lines, GAPS[1]);
        let is_hole =
            |i: &usize| rings.contains(i) || self.curves[*i].as_ref().is_none_or(|c| c.closed);
        let needed = going(parts).chain(inside.iter().copied().filter(is_hole));
        let needed: BTreeSet<usize> = needed.collect();
        let mut wrong: Vec<Notice> = wrong
            .iter()
            .map(|((p, r), i)| self.inside(*p, *r, i, &needed))
            .collect();
        for i in lost {
            // Nor whether parts lie inside it, so it is not for leaving out.
            let text = format!(
                "It can't be told where {} lies, and whether it belongs to a part. {}, or erase it.",
                self.names(&[i]),
                self.mend(i)
            );
            wrong.push(self.about(&[i], text));
        }
        let mut notes = vec![];
        if !results.is_empty() {
            let text = format!(
                "{} on NEST_ layers, from an earlier nest",
                count(&results, "object")
            );
            notes.push(self.about(&results, text));
        }
        for (layer, objects) in layers {
            let text = format!("layer {} ({})", shown(layer), count(&objects, "object"));
            notes.push(self.about(&objects, text));
        }
        for (kind, objects) in outside {
            let text = format!("{} outside every part", count(&objects, kind));
            notes.push(self.about(&objects, text));
        }
        for (kind, objects) in unread {
            let text = format!("{} that can't be copied", count(&objects, kind));
            notes.push(self.about(&objects, text));
        }
        (notes, wrong, inside)
    }

    fn whereabouts(
        &self,
        parts: &[Found],
        curve: Option<&Curve>,
        bounds: Option<[f64; 4]>,
        band: f64,
    ) -> Whereabouts {
        let mut at = Whereabouts::default();
        let Some(bounds) = bounds else {
            return at;
        };
        let [x0, y0, x1, y1] = bounds;
        let frame = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let path = curve.map_or_else(|| closed_path(&frame), |c| c.points.clone());
        // The smallest part that it lies on counts.
        let mut by_area: Vec<usize> = (0..parts.len())
            .filter(|&p| !apart(parts[p].outer.bounds, bounds, band))
            .collect();
        by_area.sort_by(|&a, &b| parts[a].outer.area.total_cmp(&parts[b].outer.area));
        for p in by_area {
            let ring = &parts[p].outer.ring;
            let l = lies(&path, ring, band);
            // What only goes round the part is another matter, see `enclosed`.
            at.round |= curve.is_none() && contains(&frame, ring[0]);
            if l.inside || curve.is_none() && !l.outside {
                at.enters.get_or_insert(p);
            }
            if l.inside && l.outside {
                at.crosses.get_or_insert(p);
            }
            if !l.outside {
                at.holder.get_or_insert(p);
            }
        }
        at
    }

    fn inside(
        &self,
        part: usize,
        reason: Reason,
        objects: &[usize],
        needed: &BTreeSet<usize>,
    ) -> Notice {
        let (part, names) = (part + 1, self.names(objects));
        // Nothing that has cuts inside it is for leaving out.
        let holds = |&i: &usize| {
            let round = self.curves[i].as_ref().filter(|c| c.closed);
            round.is_some_and(|r| {
                let inside = |j: &usize| {
                    let near = self.curves[*j]
                        .as_ref()
                        .filter(|c| !apart(c.bounds, r.bounds, 0.0));
                    near.is_some_and(|c| !lies(&c.points, &r.points[1..], 0.0).outside)
                };
                needed
                    .iter()
                    .any(|j| self.is_cut(*j) && !objects.contains(j) && inside(j))
            })
        };
        let or_leave = if objects.iter().any(holds) {
            String::new()
        } else {
            format!(", or {}", self.leave(objects, needed))
        };
        let text = match reason {
            Reason::NotSelected => format!(
                "Part {part} has something inside that is not selected: {names}. Select it too{or_leave}."
            ),
            Reason::Across => format!(
                "Part {part}: {names} lies partly on it and partly outside. Trim it{or_leave}."
            ),
            Reason::Unreadable => format!(
                "Part {part} has something inside that can't be copied: {names}. {}{or_leave}.",
                self.mend(objects[0])
            ),
            Reason::Result => format!(
                "Part {part} has something inside on a layer for results: {names}. Move it to another layer or out of the part."
            ),
        };
        self.about(objects, text)
    }

    /// What to do with something that can't be read, itself.
    pub fn mend(&self, i: usize) -> String {
        let what = kind(&self.objects[i].geometry);
        if what.contains("block") {
            "Explode it".into()
        } else if what.contains("mirrored") || what.contains("tilted") {
            "Mirror it back or draw it again".into()
        } else {
            "Draw it again".into()
        }
    }

    /// Whether something that can't be read is a line of the drawing, which may be a plate's
    /// outline, and not a block, a picture or a hatch.
    pub fn is_drawn(&self, i: usize) -> bool {
        let o = &self.objects[i].geometry;
        let what = kind(o);
        let lines = ["polyline", "circle", "ellipse", "spline", "arc", "line"];
        !matches!(o, Geometry::Unsupported { .. }) || lines.iter().any(|w| what.contains(w))
    }

    /// The box of something that can't be read and may not be passed over.
    pub fn box_of_unread(&self, i: usize) -> Option<[f64; 4]> {
        let o = &self.objects[i].geometry;
        let harmless = matches!(
            o,
            Geometry::Unsupported {
                blocks_nest: false,
                ..
            }
        );
        (!harmless && self.curves[i].is_none()).then(|| self.rough(i))?
    }

    /// Where something lies that makes no curve, in mm.
    fn rough(&self, i: usize) -> Option<[f64; 4]> {
        self.local(rough(&self.objects[i].geometry)?)
    }

    /// The way that a text takes, from corner to corner of its box.
    pub fn text_path(&self, i: usize) -> Option<[P; 2]> {
        let Geometry::Text { rotation_deg, .. } = self.objects[i].geometry else {
            return None;
        };
        let [x0, y0, x1, y1] = self.local(self.objects[i].extent?)?;
        let falls = rotation_deg.rem_euclid(180.0) > 90.0;
        Some(if falls {
            [[x0, y1], [x1, y0]]
        } else {
            [[x0, y0], [x1, y1]]
        })
    }

    /// A box of the drawing as seen from here, in mm.
    fn local(&self, bounds: [f64; 4]) -> Option<[f64; 4]> {
        let mm = |n: usize| (bounds[n] - self.origin[n % 2]) * self.settings.unit_mm;
        let [x0, y0, x1, y1] = [mm(0), mm(1), mm(2), mm(3)];
        let sound = [x0, y0, x1, y1].iter().all(|v| v.is_finite());
        sound.then(|| [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
    }

    /// `least` is the area of the smallest part, which only fits into a hole that has as much.
    fn part(&self, found: &Found, least: f64, band: f64) -> Part {
        let mut objects: Vec<usize> = found.cut().chain(found.others.iter().copied()).collect();
        objects.sort_unstable();
        let member = |&i: &usize| Member {
            handle: self.objects[i].handle.clone(),
            shape: self.objects[i].geometry.clone(),
        };
        // Nothing is nested over a mark: a hole with one in it counts as material. A text may be
        // anywhere in its box, which may also hold the whole hole.
        let boxes: Vec<[P; 4]> = (found.others.iter())
            .filter_map(|&i| self.local(self.objects[i].extent?))
            .map(|[x0, y0, x1, y1]| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
            .collect();
        let marks: Vec<Vec<P>> = (found.others.iter())
            .filter_map(|&i| Some(self.curves[i].as_ref()?.points.clone()))
            .chain(boxes.iter().map(|b| closed_path(b)))
            .collect();
        let is_free = |h: &Loop| {
            !marks.iter().any(|m| lies(m, &h.ring, band).inside)
                && !boxes.iter().any(|b| contains(b, h.ring[0]))
        };
        let mut open: Vec<&Loop> = (found.holes.iter())
            .filter(|h| h.area >= least && !h.filled && is_free(h))
            .collect();
        open.sort_by(|a, b| b.area.total_cmp(&a.area));
        open.truncate(OPEN_HOLES);
        let [x0, y0, x1, y1] = found.outer.bounds;
        let ring = |l: &Loop| -> Vec<P> { l.ring.iter().map(|p| [p[0] - x0, p[1] - y0]).collect() };
        let place = |i: &usize| objects.binary_search(i).expect("a cut is a member");
        let members_of = |l: &Loop| l.objects.iter().map(place).collect();
        let handle = |&i: &usize| self.objects[i].handle.clone();
        Part {
            polygon: Polygon {
                outer: ring(&found.outer),
                holes: open.iter().map(|h| ring(h)).collect(),
            },
            origin: [0, 1].map(|n| [x0, y0][n] / self.settings.unit_mm + self.origin[n]),
            rings: std::iter::once(members_of(&found.outer))
                .chain(open.iter().map(|h| members_of(h)))
                .collect(),
            outline: found.outer.objects.iter().map(handle).collect(),
            size: [x1 - x0, y1 - y0].map(|v| v / self.settings.unit_mm),
            members: objects.iter().map(member).collect(),
        }
    }
}

/// Whether the importer found exactly this outline with these holes.
fn comes_out(read: &dxf::Read, outer: &Loop, mut holes: Vec<&Loop>, band: f64) -> bool {
    let [one] = &read.outlines[..] else {
        return false;
    };
    read.open.is_empty()
        && read.crossing.is_empty()
        && coincide(&one.outer, &outer.drawn, band)
        && one.holes.iter().all(|ring| {
            let bounds = nestbolt_core::curves::bounds(ring);
            let same = |h: &&Loop| !apart(h.bounds, bounds, band) && coincide(ring, &h.drawn, band);
            let at = holes.iter().position(same);
            at.map(|at| holes.swap_remove(at)).is_some()
        })
        && holes.is_empty()
}

/// The smallest part that an object reaches into, crosses, and lies on as a whole.
#[derive(Default)]
struct Whereabouts {
    enters: Option<usize>,
    crosses: Option<usize>,
    holder: Option<usize>,
    /// It can't be read, and a part lies in its box.
    round: bool,
}

/// The box round a shape as drawn, sometimes a little large.
pub fn rough(shape: &Geometry) -> Option<[f64; 4]> {
    let round = |c: &P, r: f64| [c[0] - r, c[1] - r, c[0] + r, c[1] + r];
    let points = |p: Vec<P>| nestbolt_core::curves::bounds(&p);
    Some(match shape {
        Geometry::Unsupported { bounds, .. } => (*bounds)?,
        Geometry::Line { start, end } => points(vec![*start, *end]),
        Geometry::Arc { center, radius, .. } | Geometry::Circle { center, radius } => {
            round(center, radius.abs())
        }
        Geometry::Ellipse {
            center,
            major,
            ratio,
            ..
        } => round(center, major[0].hypot(major[1]) * ratio.abs().max(1.0)),
        Geometry::Polyline { vertices, .. } => {
            points(vertices.iter().map(|v| [v[0], v[1]]).collect())
        }
        Geometry::Spline { control_points, .. } => points(control_points.clone()),
        Geometry::Text { at, .. } => points(vec![*at]),
    })
}

/// All that goes along with some part.
pub fn going(found: &[Found]) -> impl Iterator<Item = usize> {
    let along = |f: &Found| f.cut().chain(f.others.iter().copied()).collect::<Vec<_>>();
    found.iter().flat_map(along)
}

fn both(a: &Loop, b: &Loop) -> Vec<usize> {
    let mut objects = [&a.objects[..], &b.objects].concat();
    objects.sort_unstable();
    objects
}

fn count(objects: &[usize], kind: &str) -> String {
    plural(objects.len(), kind)
}

fn plural(count: usize, kind: &str) -> String {
    let more = if count == 1 { "" } else { "s" };
    format!("{count} {kind}{more}")
}

/// "a, b and c", and of more than three only two.
pub fn list(items: impl Iterator<Item = String>) -> String {
    let mut items: Vec<String> = items.collect();
    if items.len() > 3 {
        let more = items.split_off(2).len();
        items.push(format!("{more} more"));
    }
    match items.pop() {
        Some(last) if !items.is_empty() => format!("{} and {last}", items.join(", ")),
        last => last.unwrap_or_default(),
    }
}

/// "a and b", and of more than two only one.
pub fn short(items: impl Iterator<Item = String>) -> String {
    let mut items: Vec<String> = items.collect();
    if items.len() > 2 {
        let more = items.split_off(1).len();
        items.push(format!("{more} more"));
    }
    items.join(" and ")
}
