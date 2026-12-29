//! The search, and the check of what will be written.
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use nestbolt_core::construct::{self, PreparedJob, Unfit};
use nestbolt_core::control::Interrupted;
use nestbolt_core::curves::fits_somehow;
use nestbolt_core::sheets::{self, Incomplete};
use nestbolt_validator::job::{self, Job, Margins, Mode, Rotations, Stock};
use nestbolt_validator::{Footprint, Polygon, RigidTransform, Units};

use crate::dxf;
use crate::parts::{Part, list, notice, number, unit_name};
use crate::shape::{Move, P, landmarks, transform};
use crate::{Copy, Geometry, Layout, Notice, Prepared, Turning};

/// Rounding that no ruler finds, in mm.
const SLACK: f64 = 1e-5;

enum Event {
    Better(Layout),
    Done(Result<Layout, Vec<Notice>>),
}

pub fn search(
    prepared: &Prepared,
    progress: &mut dyn FnMut(f64, Option<&Layout>),
) -> Result<Layout, Vec<Notice>> {
    let started = Instant::now();
    let seconds = prepared.settings.seconds;
    std::thread::scope(|scope| {
        let (events, inbox) = channel();
        scope.spawn(move || {
            let work = AssertUnwindSafe(|| nest(prepared, started, &events));
            let _ = events.send(Event::Done(
                catch_unwind(work).unwrap_or_else(|_| Err(broken())),
            ));
        });
        let mut best = None;
        loop {
            let left = (seconds - started.elapsed().as_secs_f64()).max(0.0);
            progress(left, best.as_ref());
            match inbox.recv_timeout(Duration::from_secs(1)) {
                Ok(Event::Better(layout)) => best = Some(layout),
                Ok(Event::Done(result)) => return result,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(broken()),
            }
        }
    })
}

pub fn broken() -> Vec<Notice> {
    vec![notice(
        "The nest stopped because of a mistake in the plugin. Nothing was changed in the drawing.",
    )]
}

fn nest(
    prepared: &Prepared,
    started: Instant,
    events: &Sender<Event>,
) -> Result<Layout, Vec<Notice>> {
    let (job, unplaced) = fitting(prepared)?;
    if job.parts.is_empty() {
        return Ok(Layout {
            sheets: 0,
            sheet_step: sheet_step(prepared),
            copies: vec![],
            unplaced,
            asked: asked(prepared),
        });
    }
    let left = prepared.settings.seconds - started.elapsed().as_secs_f64();
    let options = sheets::Options {
        seconds: left.max(0.1),
        first_look: true,
        ..sheets::Options::default()
    };
    let (found, inbox) = channel();
    std::thread::scope(|scope| {
        let job = &job;
        let engine = scope.spawn(move || {
            sheets::optimize(job, options, |_, layout| {
                let _ = layout().map(|layout| found.send(layout));
            })
        });
        let mut best = None;
        // The checks may fall behind the engine: only its newest layout counts.
        while let Ok(newest) = inbox.recv() {
            let newest = inbox.try_iter().last().unwrap_or(newest);
            if let Ok(layout) = written(prepared, job, &newest, &unplaced) {
                let _ = events.send(Event::Better(layout.clone()));
                best = Some(layout);
            }
        }
        let end = match engine.join() {
            Ok(Ok(result)) => {
                written(prepared, job, &result.layout, &unplaced).map_err(|n| vec![n])
            }
            Ok(Err(error)) => Err(if let Some(incomplete) = error.downcast_ref() {
                out_of_time(prepared, incomplete)
            } else if error.is::<Interrupted>() {
                out_of_time(
                    prepared,
                    &Incomplete {
                        seconds: 0.0,
                        placed: vec![],
                    },
                )
            } else {
                vec![without_layout(&said(error))]
            }),
            Err(_) => Err(broken()),
        };
        end.or_else(|why| best.ok_or(why))
    })
}

fn asked(prepared: &Prepared) -> usize {
    prepared.list.len() * prepared.settings.copies as usize
}

/// In drawing units.
fn sheet_step(prepared: &Prepared) -> f64 {
    prepared.settings.sheet[0] * 1.1
}

fn job(prepared: &Prepared, parts: &[usize]) -> Job {
    let s = &prepared.settings;
    let mm = |v: f64| v * s.unit_mm;
    let rotations = match s.turning {
        Turning::Any => Rotations::Free,
        Turning::Quarter => Rotations::Step { degrees: 90.0 },
        Turning::None => Rotations::List { degrees: vec![0.0] },
    };
    let part = |&i: &usize| job::Part {
        id: i.to_string(),
        quantity: s.copies,
        geometry: vec![prepared.list[i].polygon.clone()],
        rotations: rotations.clone(),
        allow_mirror: false,
        priority: 1.0,
    };
    Job {
        version: 1,
        name: "nest".into(),
        units: Units::Mm,
        parts: parts.iter().map(part).collect(),
        stocks: vec![Stock {
            id: "sheet".into(),
            width: mm(s.sheet[0]),
            height: mm(s.sheet[1]),
            count: None,
            margins: Margins::default(),
            outline: vec![],
            defects: vec![],
        }],
        // The polygons may lie this far inside the curves they stand for.
        clearance: mm(s.gap) + 2.0 * prepared.tolerance,
        edge_clearance: mm(s.margin) + prepared.tolerance,
        mode: Mode::All,
    }
}

/// The job without the parts that fit on no sheet, and those parts by name.
fn fitting(prepared: &Prepared) -> Result<(Job, Vec<Notice>), Vec<Notice>> {
    let unfit = |job: &Job| -> Result<Option<usize>, String> {
        let together = PreparedJob::new(job).map_err(said)?;
        match together.ensure_parts_fit(construct::Options::default()) {
            Ok(()) => Ok(None),
            Err(error) => match error.downcast_ref::<Unfit>() {
                Some(unfit) => unfit.part.parse().map(Some).map_err(said),
                None => Err(said(error)),
            },
        }
    };
    let too_fine = |i: usize, why: String| {
        let part = &prepared.list[i];
        let text = format!(
            "Part {} can't be nested, its outline comes too near to itself",
            i + 1
        );
        Notice {
            text: format!("{text} or has pieces that are too small ({why}). Redraw it there."),
            handles: part.outline.clone(),
        }
    };
    // The engine's own answer costs more, so it is asked for one part alone only in doubt.
    let mut parts = vec![];
    for i in 0..prepared.list.len() {
        let alone = job(prepared, &[i]);
        let mut sheet = alone.stocks[0].clone();
        sheet.margins = Margins {
            left: alone.edge_clearance,
            right: alone.edge_clearance,
            bottom: alone.edge_clearance,
            top: alone.edge_clearance,
        };
        let fits = fits_somehow(&alone.parts[0], &sheet)
            || (unfit(&alone).map_err(|why| vec![too_fine(i, why)])?).is_none();
        if fits {
            parts.push(i);
        }
    }
    while !parts.is_empty() {
        match unfit(&job(prepared, &parts)) {
            Ok(None) => break,
            Ok(Some(i)) => parts.retain(|&p| p != i),
            Err(why) => {
                let alone = |&i: &usize| Some(too_fine(i, unfit(&job(prepared, &[i])).err()?));
                let blamed: Vec<Notice> = parts.iter().filter_map(alone).collect();
                let nobody = vec![without_layout(&why)];
                return Err(if blamed.is_empty() { nobody } else { blamed });
            }
        }
    }
    let too_large = (0..prepared.list.len()).filter(|i| !parts.contains(i));
    let unplaced = too_large.map(|i| {
        let part = &prepared.list[i];
        let [w, h] = part.size.map(number);
        let unit = unit_name(prepared.settings.unit_mm);
        let copies = prepared.settings.copies;
        let turned = match prepared.settings.turning {
            Turning::None => "and may not be turned",
            _ => "however it is turned",
        };
        Notice {
            text: format!(
                "{copies} of part {} (its {w} x {h}{unit} does not fit the sheet inside the margin, {turned})",
                i + 1
            ),
            handles: part.outline.clone(),
        }
    });
    let unplaced = unplaced.collect();
    Ok((job(prepared, &parts), unplaced))
}

fn said(error: impl std::fmt::Display) -> String {
    format!("{error:#}")
}

fn without_layout(why: &str) -> Notice {
    notice(format!("The search ended without a layout: {why}."))
}

fn out_of_time(prepared: &Prepared, incomplete: &Incomplete) -> Vec<Notice> {
    let asked = asked(prepared);
    let placed = incomplete.placed.len();
    let mut notices = vec![notice(format!(
        "The time ended before every copy had a place: {placed} of {asked} found one. Allow more time or ask for fewer copies."
    ))];
    let (mut missing, mut handles) = (vec![], vec![]);
    for (i, part) in prepared.list.iter().enumerate() {
        let id = i.to_string();
        let found = incomplete.placed.iter().filter(|p| **p == id).count();
        let short = prepared.settings.copies as usize - found;
        if short > 0 {
            missing.push(format!("{short} of part {}", i + 1));
            handles.extend(part.outline.iter().cloned());
        }
    }
    if placed > 0 {
        let text = format!("Missing: {}.", list(missing.into_iter()));
        notices.push(Notice { text, handles });
    }
    notices
}

/// The engine's layout as copies of the original objects, checked as they will be written.
fn written(
    prepared: &Prepared,
    job: &Job,
    raw: &job::Layout,
    unplaced: &[Notice],
) -> Result<Layout, Notice> {
    let wrong = |why: &str| notice(format!("The layout found did not pass the check: {why}."));
    let report = job::validate(job, raw).map_err(|e| wrong(&said(e)))?;
    if !report.valid {
        let first = report.violations.first();
        return Err(wrong(first.map_or("", |v| &v.message)));
    }
    let s = &prepared.settings;
    let step = sheet_step(prepared);
    let mut copies = vec![];
    for p in &raw.placements {
        let part: usize = p.part_id.parse().map_err(|_| wrong("an unknown part"))?;
        let sheet = raw.sheets.iter().position(|s| s.id == p.sheet_id);
        let sheet = sheet.ok_or_else(|| wrong("an unknown sheet"))?;
        if p.transform.mirrored {
            return Err(wrong("a part is mirrored"));
        }
        let mut turn_deg = p.transform.rotation_radians.to_degrees().rem_euclid(360.0);
        if s.turning != Turning::Any {
            turn_deg = (turn_deg / 90.0).round() * 90.0 % 360.0;
        }
        // The engine turned the part about its own origin, the drawing turns about its.
        let Part {
            origin, members, ..
        } = &prepared.list[part];
        let [x, y] = Move::new(turn_deg, [0.0, 0.0]).vector(*origin);
        let [tx, ty] = p.transform.translation.map(|v| v / s.unit_mm);
        copies.push(Copy {
            part,
            number: p.copy_index + 1,
            sheet,
            turn_deg,
            shift: [tx + sheet as f64 * step - x, ty - y],
            members: members.iter().map(|m| m.handle.clone()).collect(),
        });
    }
    copies.sort_by_key(|c| (c.sheet, c.part, c.number));
    let layout = Layout {
        sheets: raw.sheets.len(),
        sheet_step: step,
        copies,
        unplaced: unplaced.to_vec(),
        asked: asked(prepared),
    };
    let turned = |copy: &Copy, handle: &str| {
        let mut members = prepared.list[copy.part].members.iter();
        let member = members.find(|m| m.handle == handle)?;
        transform(&member.shape, copy.turn_deg, copy.shift)
    };
    check(prepared, &layout, &turned)?;
    Ok(layout)
}

pub fn check(
    prepared: &Prepared,
    layout: &Layout,
    written: &dyn Fn(&Copy, &str) -> Option<Geometry>,
) -> Result<(), Notice> {
    let wrong = |why: String, handles: &[&str]| Notice {
        text: format!("The layout did not pass the check: {why}."),
        handles: handles.iter().map(|h| h.to_string()).collect(),
    };
    counted(prepared, layout).map_err(|why| wrong(why, &[]))?;
    let s = &prepared.settings;
    let mut sheets: Vec<Vec<(String, Footprint)>> = vec![vec![]; layout.sheets];
    for copy in &layout.copies {
        let part = &prepared.list[copy.part];
        let name = format!("copy {} of part {}", copy.number, copy.part + 1);
        let m = Move::new(copy.turn_deg, copy.shift);
        let mut shapes = vec![];
        for member in &part.members {
            let handle = member.handle.as_str();
            let shape = written(copy, handle);
            let shape = shape.ok_or_else(|| wrong(format!("{name} lacks {handle}"), &[handle]))?;
            if !moved(&member.shape, &shape, m) {
                let why = format!("{handle} in {name} is not its original turned and moved");
                return Err(wrong(why, &[handle]));
            }
            shapes.push(shape);
        }
        let left = copy.sheet as f64 * layout.sheet_step * s.unit_mm;
        let footprint = rebuilt(part, &shapes, m, s.unit_mm, left, prepared.tolerance);
        let footprint = footprint.map_err(|why| wrong(format!("{name}: {why}"), &[]))?;
        sheets[copy.sheet].push((name, footprint));
    }
    sheets
        .iter_mut()
        .try_for_each(|sheet| clear(prepared, sheet).map_err(|why| wrong(why, &[])))
}

/// Every copy once, with all of its members, on a sheet that exists; the others named.
fn counted(prepared: &Prepared, layout: &Layout) -> Result<(), String> {
    let copies = prepared.settings.copies;
    let mut seen = BTreeSet::new();
    for c in &layout.copies {
        let part = prepared.list.get(c.part).ok_or("an unknown part")?;
        let name = format!("copy {} of part {}", c.number, c.part + 1);
        if !(1..=copies).contains(&c.number) || !seen.insert((c.part, c.number)) {
            return Err(format!("{name} is one too many"));
        }
        if c.sheet >= layout.sheets {
            return Err(format!("{name} is on no sheet"));
        }
        if !part.members.iter().map(|m| &m.handle).eq(&c.members) {
            return Err(format!("{name} has not all of its objects"));
        }
    }
    let whole = |part: usize| (1..=copies).all(|n| seen.contains(&(part, n)));
    let short = (0..prepared.list.len()).filter(|&p| !whole(p)).count();
    if short != layout.unplaced.len() || layout.asked != asked(prepared) {
        return Err("copies are missing and not named".into());
    }
    let used: BTreeSet<usize> = layout.copies.iter().map(|c| c.sheet).collect();
    if used.len() != layout.sheets {
        return Err("a sheet is empty".into());
    }
    Ok(())
}

/// Whether `shape` is `original` after the move, told from the points that fix them.
fn moved(original: &Geometry, shape: &Geometry, m: Move) -> bool {
    let ((from, a), (to, b)) = (landmarks(original), landmarks(shape));
    let near = |x: f64, y: f64| (x - y).abs() <= 1e-9 + 1e-12 * x.abs().max(y.abs());
    let text = |g: &Geometry| match g {
        Geometry::Text { value, .. } => value.clone(),
        _ => String::new(),
    };
    // What a turn loses is a share of the largest number in it.
    let size = from.iter().flatten().fold(0.0_f64, |m, v| m.max(v.abs()));
    let same = |p: &P, q: &P| {
        let p = m.point(*p);
        let within = 1e-9 + 1e-14 * size;
        (p[0] - q[0]).abs() <= within && (p[1] - q[1]).abs() <= within
    };
    std::mem::discriminant(original) == std::mem::discriminant(shape)
        && (from.len(), a.len()) == (to.len(), b.len())
        && std::iter::zip(&from, &to).all(|(p, q)| same(p, q))
        && std::iter::zip(&a, &b).all(|(x, y)| near(*x, *y))
        && text(original) == text(shape)
}

/// The outline that the written shapes make, on their sheet, in mm.
fn rebuilt(
    part: &Part,
    shapes: &[Geometry],
    m: Move,
    unit: f64,
    left: f64,
    tolerance: f64,
) -> Result<Footprint, String> {
    let moved = |p: &P| {
        let drawn = [0, 1].map(|n| p[n] / unit + part.origin[n]);
        let [x, y] = m.point(drawn);
        [x * unit - left, y * unit]
    };
    let drawn = std::iter::once(&part.polygon.outer).chain(&part.polygon.holes);
    let ring = |(members, drawn): (&Vec<usize>, &Vec<P>)| {
        let shapes: Vec<&Geometry> = members.iter().map(|&m| &shapes[m]).collect();
        let mut read = dxf::read(&shapes, unit, [left, 0.0], tolerance)?;
        if !read.open.is_empty() || read.outlines.len() + read.crossing.len() != 1 {
            return Err(String::from("an outline does not close"));
        }
        // How an outline that touches itself is filled in changes with its turn.
        let one = read.outlines.pop().filter(|_| !read.filled);
        Ok(one.map_or_else(|| drawn.iter().map(moved).collect(), |o| o.polygon.outer))
    };
    let mut rings = part.rings.iter().zip(drawn).map(ring);
    let polygon = Polygon {
        outer: rings.next().ok_or("no outline")??,
        holes: rings.collect::<Result<_, _>>()?,
    };
    Footprint::new(&polygon, Units::Mm, RigidTransform::default()).map_err(said)
}

/// Every copy inside the margin and the gap apart. The search kept its polygons further away, by
/// the tolerance; these start their arcs elsewhere, so what is asked here is the bare distance.
fn clear(prepared: &Prepared, sheet: &mut [(String, Footprint)]) -> Result<(), String> {
    let s = &prepared.settings;
    // On a map a shape can't be turned and moved more exactly than its coordinates are.
    let origins = prepared.list.iter().flat_map(|p| p.origin);
    let farthest = origins.fold(0.0_f64, |m, v| m.max(v.abs())) * s.unit_mm;
    let slack = SLACK + 8.0 * f64::EPSILON * farthest;
    let [w, h] = s.sheet.map(|v| v * s.unit_mm + slack);
    let corners = vec![[-slack, -slack], [w, -slack], [w, h], [-slack, h]];
    let polygon = Polygon {
        outer: corners,
        holes: vec![],
    };
    let whole = Footprint::new(&polygon, Units::Mm, RigidTransform::default()).map_err(said)?;
    let gap = (s.gap * s.unit_mm - slack).max(0.0);
    sheet.sort_by(|a, b| a.1.bounds()[0].total_cmp(&b.1.bounds()[0]));
    for (i, (name, a)) in sheet.iter().enumerate() {
        let on = a.inside(&whole, s.margin * s.unit_mm).map_err(said)?;
        if on.outside_area > 0.0 || on.clearance_violation {
            return Err(format!("{name} is too near to the sheet's edge"));
        }
        let reach = a.bounds()[2] + gap + slack;
        let next = sheet[i + 1..].iter();
        for (other, b) in next.take_while(|(_, b)| b.bounds()[0] <= reach) {
            let pair = a.compare(b, gap).map_err(said)?;
            if pair.overlap_ratio > 1e-6 || pair.clearance_violation {
                return Err(format!("{name} is too near to {other}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Object, Role, Settings, prepare};

    fn two_plates() -> Prepared {
        let plate = |handle: &str, x: f64| Object {
            handle: handle.into(),
            layer: "CUT".into(),
            selected: true,
            geometry: Geometry::Polyline {
                vertices: [[x, 0.0], [x + 90.0, 0.0], [x + 40.0, 30.0], [x, 30.0]]
                    .map(|[x, y]| [x, y, 0.0, 0.0, 0.0])
                    .to_vec(),
                closed: true,
            },
            extent: None,
        };
        let settings = Settings {
            sheet: [300.0, 200.0],
            gap: 2.0,
            margin: 5.0,
            turning: Turning::Any,
            copies: 3,
            seconds: 1.0,
            unit_mm: 1.0,
            roles: [("CUT".to_string(), Role::Cut)].into(),
        };
        let objects = [plate("A", 0.0), plate("B", 500.0)];
        prepare(&objects, &settings).unwrap_or_else(|n| panic!("{n:?}"))
    }

    #[test]
    fn only_a_sound_layout_of_the_engine_is_written() {
        let prepared = two_plates();
        let (mut job, unplaced) = fitting(&prepared).unwrap();
        let options = sheets::Options {
            seconds: 0.5,
            ..Default::default()
        };
        let good = sheets::optimize(&job, options, |_, _| {}).unwrap().layout;
        let layout = written(&prepared, &job, &good, &unplaced).unwrap();
        assert_eq!(layout.copies.len(), 6);
        let bad = |job: &Job, change: &dyn Fn(&mut job::Layout)| {
            let mut raw = good.clone();
            change(&mut raw);
            written(&prepared, job, &raw, &unplaced).unwrap_err().text
        };
        bad(&job, &|l| drop(l.placements.pop()));
        bad(&job, &|l| l.placements[0].transform.translation[0] += 400.0);
        bad(&job, &|l| {
            l.placements[0].transform = l.placements[1].transform
        });
        // Even where the engine may mirror, the drawing may not.
        for part in &mut job.parts {
            (part.allow_mirror, part.quantity) = (true, 1);
        }
        let one = |l: &mut job::Layout| {
            l.placements.retain(|p| p.copy_index == 0);
            for (i, p) in l.placements.iter_mut().enumerate() {
                p.sheet_id = l.sheets[0].id.clone();
                p.transform = RigidTransform {
                    translation: [100.0, 10.0 + 100.0 * i as f64],
                    rotation_radians: 0.0,
                    mirrored: true,
                };
            }
            l.sheets.truncate(1);
        };
        assert!(bad(&job, &one).contains("mirrored"));
    }

    #[test]
    fn what_the_time_did_not_reach_is_counted() {
        let prepared = two_plates();
        let placed = ["0", "0", "1", "0"].map(String::from).to_vec();
        let incomplete = Incomplete {
            seconds: 1.0,
            placed,
        };
        let notices = out_of_time(&prepared, &incomplete);
        assert!(notices[0].text.contains("4 of 6"));
        assert_eq!(notices[1].text, "Missing: 2 of part 2.");
        assert_eq!(notices[1].handles, ["B"]);
    }
}
