//! The role that a layer probably has, from what is on it. Outlines inside outlines can't be read:
//! a frame round plates, a plate round its holes and a countersink round a hole look alike. So
//! where a layer goes round another one's outlines there is no guess, and the person chooses.
use std::collections::{BTreeMap, BTreeSet};

use crate::parts::is_result;
use crate::rims::{Rim, rims};
use crate::shape::{Curve, curve, far, middle_of, moved_by};
use crate::{Geometry, Object, Role};

/// Parts of names that say that a layer is not cut through, in small letters.
const MARKS: [&str; 9] = [
    "bend", "fold", "bieg", "kant", "mark", "grav", "etch", "score", "scribe",
];

/// Why there is no guess for a layer, and what the person has to know to choose.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    /// The handles that the doubt is about.
    pub outlines: Vec<String>,
    /// One short line, without the layer's name.
    pub reason: String,
    pub text: String,
}

/// The same for this side, with the size of the largest of them.
pub struct Doubt {
    pub objects: Vec<usize>,
    pub size: f64,
    pub reason: String,
    pub text: String,
}

/// What is known of a layer before the person says anything.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub role: Result<Role, Question>,
    /// Its closed outlines, or what can't be read by the box round it, that go round or lie inside
    /// a selected one, whatever the layer of that: an answer covers these and no others.
    pub outlines: Vec<String>,
}

pub fn guess_roles(objects: &[Object]) -> BTreeMap<String, Role> {
    let guesses = guesses(objects).into_iter();
    guesses
        .filter(|(_, g)| g.selected)
        .filter_map(|(l, g)| Some((l, g.role.ok()?)))
        .collect()
}

pub fn proposals(objects: &[Object]) -> BTreeMap<String, Proposal> {
    let handle = |&i: &usize| objects[i].handle.clone();
    let question = |d: Doubt| Question {
        outlines: d.objects.iter().map(handle).collect(),
        reason: d.reason,
        text: d.text,
    };
    let proposal = |(layer, g): (String, Guess)| {
        let outlines = g.nested.iter().map(handle).collect();
        let role = g.role.map_err(question);
        (layer, Proposal { role, outlines })
    };
    guesses(objects).into_iter().map(proposal).collect()
}

/// The same for this side.
pub struct Guess {
    pub role: Result<Role, Doubt>,
    selected: bool,
    nested: BTreeSet<usize>,
}

/// An outline, by the layer it is on, or no name if it is drawn on several.
struct Outline<'a> {
    layer: &'a str,
    selected: bool,
    /// Not just a box round something.
    read: bool,
    rim: Rim,
}

pub fn says_mark(layer: &str) -> bool {
    let layer = layer.to_lowercase().replace("sketch", "");
    MARKS.iter().any(|w| layer.contains(w))
}

/// For each layer its probable role, or why nobody can say. Only what is selected decides it.
pub fn guesses(objects: &[Object]) -> BTreeMap<String, Guess> {
    let drawn: Vec<usize> = (0..objects.len()).collect();
    // The results of an earlier nest never count as selected.
    let selected = |i: &usize| objects[*i].selected && !is_result(&objects[*i].layer);
    let origin = middle_of((drawn.iter().filter(|i| selected(i))).map(|&i| &objects[i].geometry));
    let read = |&i: &usize| {
        let shape = moved_by(&objects[i].geometry, origin)?;
        let [x0, y0, x1, y1] = crate::parts::rough(&shape)?;
        let line = curve(&shape, 1.0, 1e-3 * far([x0, y0], [x1, y1]).max(1e-6))?;
        let is_text = matches!(objects[i].geometry, Geometry::Text { .. });
        (!is_text).then_some((i, line))
    };
    let curves: Vec<(usize, Curve)> = drawn.iter().filter_map(read).collect();
    let corners = curves
        .iter()
        .filter(|(i, _)| selected(i))
        .flat_map(|(_, c)| {
            let [x0, y0, x1, y1] = c.bounds;
            [[x0, y0], [x1, y1]]
        });
    let [x0, y0, x1, y1] = nestbolt_core::curves::bounds(&corners.collect::<Vec<_>>());
    // The unit isn't known here, so a share of the drawing's size decides what is a gap.
    let size = far([x0, y0], [x1, y1]);
    let size = if size.is_finite() {
        size.max(1e-6)
    } else {
        1.0
    };
    let gaps = [1e-5, 1e-4, 1e-3].map(|g| g * size);

    let mut lines: BTreeMap<(&str, bool), Vec<(usize, &Curve)>> = BTreeMap::new();
    for i in &drawn {
        lines.entry((&objects[*i].layer, selected(i))).or_default();
    }
    for (i, c) in &curves {
        let key = (objects[*i].layer.as_str(), selected(i));
        lines.entry(key).or_default().push((*i, c));
    }
    let mut all: Vec<Outline> = vec![];
    let mut open: [Vec<(usize, &Curve)>; 2] = Default::default();
    let mut close = |layer, selected, lines: &[(usize, &Curve)]| {
        let found = rims(lines, &gaps, 0.1);
        let used: BTreeSet<usize> = found.iter().flat_map(|r| r.objects.clone()).collect();
        all.extend(found.into_iter().map(|rim| Outline {
            layer,
            selected,
            read: true,
            rim,
        }));
        used
    };
    for (&(layer, selected), lines) in &lines {
        let used = close(layer, selected, lines);
        let left = lines.iter().filter(|(i, _)| !used.contains(i));
        open[usize::from(selected)].extend(left);
    }
    // What is left may close together with lines of another layer.
    for (n, lines) in open.iter().enumerate() {
        close("", n == 1, lines);
    }
    let boxes = drawn.iter().filter_map(|&i| {
        let Geometry::Unsupported {
            bounds: Some(_),
            blocks_nest: true,
            ..
        } = objects[i].geometry
        else {
            return None;
        };
        let [x0, y0, x1, y1] = crate::parts::rough(&objects[i].geometry)?;
        let [x, y] = origin;
        Some(Outline {
            layer: &objects[i].layer,
            selected: selected(&i),
            read: false,
            rim: Rim::of_box(i, [x0 - x, y0 - y, x1 - x, y1 - y]),
        })
    });
    all.extend(boxes);
    // From left to right, so that only the near ones are looked at.
    all.sort_by(|a, b| a.rim.bounds[0].total_cmp(&b.rim.bounds[0]));
    let holds = |a: &Rim, b: &Rim| b.width() < a.width() && a.holds(&b.ring, b.bounds, gaps[0]);
    let inside = |outer: &Outline| -> Vec<usize> {
        let [left, _, right, _] = outer.rim.bounds;
        let first = all.partition_point(|o| o.rim.bounds[0] < left - gaps[0]);
        let near = (first..all.len()).take_while(|&n| all[n].rim.bounds[0] <= right);
        near.filter(|&n| (outer.selected || all[n].selected) && holds(&outer.rim, &all[n].rim))
            .collect()
    };
    let held: Vec<Vec<usize>> = all.iter().map(inside).collect();
    let mut nested: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for (outer, held) in all.iter().zip(&held).filter(|(_, held)| !held.is_empty()) {
        let inner = held.iter().map(|&n| &all[n]).filter(|_| outer.selected);
        for &i in inner.chain([outer]).flat_map(|o| &o.rim.objects) {
            nested.entry(&objects[i].layer).or_default().insert(i);
        }
    }
    let is_line = |i: &usize| matches!(objects[*i].geometry, Geometry::Line { .. });
    let guess = |layer: &str| {
        let own: Vec<usize> = (0..all.len())
            .filter(|&n| all[n].layer == layer && all[n].selected && all[n].read)
            .collect();
        let (mut round, mut others): (Vec<&Rim>, usize) = (vec![], 0);
        for &n in &own {
            let foreign = held[n].iter().map(|&n| &all[n]);
            let foreign = foreign.filter(|o| o.selected && o.read && o.layer != layer);
            let mut held: Vec<&Rim> = foreign.map(|o| &o.rim).collect();
            if held.is_empty() {
                continue;
            }
            round.push(&all[n].rim);
            // Those that lie in another one of them don't count.
            held.sort_by(|a, b| b.width().total_cmp(&a.width()));
            let mut outer: Vec<&Rim> = vec![];
            for r in held {
                if !outer.iter().any(|o| holds(o, r)) {
                    outer.push(r);
                }
            }
            others += outer.len();
        }
        let own: Vec<&Rim> = own.into_iter().map(|n| &all[n].rim).collect();
        let closed: usize = own.iter().map(|r| r.objects.len()).sum();
        let has_open = lines.get(&(layer, true)).map_or(0, Vec::len) > closed;
        let ring = |rim: &&&Rim| {
            let loose = rim.objects.len() > 2 && rim.objects.iter().all(is_line);
            let around = |o: &Outline| {
                o.selected && o.read && (o.layer != layer || has_open) && holds(&o.rim, rim)
            };
            loose && all.iter().any(around)
        };
        let doubt = |rims: &[&Rim], reason: String, text: String| {
            let mut objects: Vec<usize> = rims.iter().flat_map(|r| r.objects.clone()).collect();
            objects.sort_unstable();
            Err(Doubt {
                objects,
                size: rims.iter().map(|r| r.width()).fold(0.0, f64::max),
                reason,
                text,
            })
        };
        if !round.is_empty() {
            let one = round.len() == 1;
            let (outline, go) = if one {
                ("The outline", "goes")
            } else {
                ("Outlines", "go")
            };
            let more = if others == 1 { "" } else { "s" };
            // A frame's layer may have its title on it, or a plate.
            let frame = if own.len() > round.len() {
                "Only the drawing's frame and title"
            } else {
                "The drawing's frame"
            };
            let reason = if one {
                format!("Goes round {others} other{more}.")
            } else {
                format!("They go round {others} other{more}.")
            };
            let text = format!(
                "{outline} on layer {layer} {go} round {others} other{more}. {frame}: choose Leave out. A plate with holes: choose Cut. Countersinks, grooves or bend lines: choose Mark."
            );
            doubt(&round, reason, text)
        } else if own.is_empty() || says_mark(layer) {
            Ok(Role::Mark)
        } else if let Some(rim) = own.iter().find(ring) {
            let text = format!(
                "Lines on layer {layer} close to a ring inside an outline. Bend lines: choose Mark. An opening: choose Cut."
            );
            doubt(&[*rim], "Its lines close to a ring.".into(), text)
        } else {
            Ok(Role::Cut)
        }
    };
    let mut guesses = BTreeMap::new();
    for &(layer, selected) in lines.keys() {
        // The selected half of a layer comes last and is the one that counts.
        let guess = Guess {
            role: if selected {
                guess(layer)
            } else {
                Ok(Role::Mark)
            },
            selected,
            nested: nested.get(layer).cloned().unwrap_or_default(),
        };
        guesses.insert(layer.to_owned(), guess);
    }
    guesses
}
