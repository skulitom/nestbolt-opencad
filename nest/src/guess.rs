//! The role that a layer probably has, from what is on it. Outlines inside outlines can't be read:
//! a frame round plates, a plate round its holes and a countersink round a hole look alike. So
//! where a layer goes round another one's outlines there is no guess, and the person chooses.
use std::collections::{BTreeMap, BTreeSet};

use crate::loose::{Inner, are_left, gone_round};
use crate::names::{says_cut, says_dimension, says_mark, says_pocket, shown};
use crate::parts::is_result;
use crate::rims::{Rim, rims, ringed};
use crate::shape::{Curve, P, curve, far, middle_of, moved_by};
use crate::{Geometry, Object, Role};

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

/// A question that is not asked: the lines may belong to outlines beside the selection. If they
/// don't, these are the holes of a plate, so whoever nests them has to say it.
pub struct Withheld {
    pub lines: Vec<usize>,
    pub round: Vec<usize>,
}

/// The same for this side.
pub struct Guess {
    pub withheld: Option<Withheld>,
    pub role: Result<Role, Doubt>,
    selected: bool,
    nested: BTreeSet<usize>,
}

/// An outline, by the layer it is on, or none if it is drawn on several.
struct Outline<'a> {
    layer: Option<&'a str>,
    selected: bool,
    /// Not just a box round something.
    read: bool,
    rim: Rim,
}

/// Lines of one layer that close to nothing.
#[derive(Default)]
struct Loose<'a> {
    objects: Vec<usize>,
    curves: Vec<&'a Curve>,
    /// How many outlines of other layers they go round, if that is worth a question.
    others: usize,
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
    // Dimensions lie side by side and look like fields, or like something round a plate. Of the
    // lines on their layers only those count that close to an outline by themselves.
    let mut dimensions: BTreeSet<&str> = BTreeSet::new();
    let mut dimensioned: BTreeSet<&str> = BTreeSet::new();
    for ((layer, selected), lines) in &mut lines {
        if says_dimension(layer) {
            let (rings, before) = (ringed(lines, gaps[0]), lines.len());
            lines.retain(|(i, c)| c.closed || rings.contains(i));
            dimensions.insert(layer);
            if *selected && lines.len() < before {
                dimensioned.insert(layer);
            }
        }
    }
    let mut all: Vec<Outline> = vec![];
    let mut open: [Vec<(usize, &Curve)>; 2] = Default::default();
    let mut close = |layer, selected, lines: &[(usize, &Curve)]| {
        let mut found = rims(lines, &gaps, 0.1);
        // Lines without order, like dimensions side by side: only what they go round counts.
        found.retain(|r| !r.is_tangle() || r.is_ring);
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
        let used = close(Some(layer), selected, lines);
        let left = lines.iter().filter(|(i, _)| !used.contains(i));
        open[usize::from(selected)].extend(left);
    }
    // What is left may close together with lines of another layer.
    for (n, lines) in open.iter().enumerate() {
        close(None, n == 1, lines);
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
            layer: Some(&objects[i].layer),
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
    // The smallest outline round each one.
    let sound = |n: usize| all[n].selected && all[n].read;
    let mut around: Vec<Option<usize>> = vec![None; all.len()];
    for outer in (0..all.len()).filter(|&n| sound(n)) {
        for &n in held[outer].iter().filter(|&&n| sound(n)) {
            let width = |n: usize| all[n].rim.width();
            if around[n].is_none_or(|a| width(outer) < width(a)) {
                around[n] = Some(outer);
            }
        }
    }
    // The layers of what lies directly in an outline, its own too.
    let mut within: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
    for (outline, outer) in all.iter().zip(&around) {
        if let (Some(layer), Some(outer)) = (outline.layer, outer) {
            within.entry(*outer).or_default().insert(layer);
        }
    }
    // The loose lines of a layer, and the outermost outlines that they go round.
    let outermost: Vec<&Outline> = (0..all.len())
        .filter(|&n| sound(n) && around[n].is_none())
        .map(|n| &all[n])
        .collect();
    let inner: Vec<Inner> = outermost.iter().map(|o| o.rim.inner()).collect();
    // Outlines beside the selection: what runs through them may belong to them.
    let is_beside = |n: &usize| {
        let Outline { rim, read, .. } = &all[*n];
        let is_outline = *read && !(rim.is_rough || rim.is_net);
        is_outline && !sound(*n) && !held[*n].iter().any(|&n| sound(n))
    };
    let beside = (0..all.len()).filter(is_beside);
    let beside: Vec<Inner> = beside.map(|n| all[n].rim.inner()).collect();
    let mut loose: BTreeMap<(&str, bool), Loose> = BTreeMap::new();
    for (selected, lines) in [(false, &open[0]), (true, &open[1])] {
        for (i, c) in lines {
            let key = (objects[*i].layer.as_str(), selected);
            let loose = loose.entry(key).or_default();
            loose.objects.push(*i);
            loose.curves.push(*c);
        }
    }
    let mut withheld: BTreeMap<&str, Withheld> = BTreeMap::new();
    for ((layer, selected), loose) in &mut loose {
        let round = gone_round(&loose.curves, &inner, gaps[0]);
        let is_foreign = |n: &&usize| outermost[**n].layer != Some(*layer);
        let foreign = round.iter().filter(is_foreign).count();
        if *selected && foreign > 0 {
            if are_left(&loose.curves, &inner, &round, &beside, gaps[0]) {
                loose.others = foreign;
            } else {
                let objects = round.iter().flat_map(|&n| &outermost[n].rim.objects);
                let (lines, round) = (loose.objects.clone(), objects.copied().collect());
                withheld.insert(layer, Withheld { lines, round });
            }
        }
        let round: Vec<&Outline> = round.into_iter().map(|n| outermost[n]).collect();
        let lines = loose.objects.iter().filter(|_| !round.is_empty());
        for &i in round.iter().flat_map(|o| &o.rim.objects).chain(lines) {
            nested.entry(&objects[i].layer).or_default().insert(i);
        }
    }
    let text = |o: &Object| match o.geometry {
        Geometry::Text { at, .. } => Some([at[0] - origin[0], at[1] - origin[1]]),
        _ => None,
    };
    let texts: Vec<P> = objects.iter().filter_map(text).collect();
    let is_line = |i: &usize| matches!(objects[*i].geometry, Geometry::Line { .. });
    let guess = |layer: &str| {
        let name = shown(layer);
        let own: Vec<usize> = (0..all.len())
            .filter(|&n| all[n].layer == Some(layer) && all[n].selected && all[n].read)
            .collect();
        let (mut round, mut others): (Vec<&Rim>, usize) = (vec![], 0);
        for &n in &own {
            let foreign = held[n].iter().map(|&n| &all[n]);
            let foreign = foreign.filter(|o| o.selected && o.read && o.layer != Some(layer));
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
        let in_two = |n: &&usize| {
            around[**n].is_some_and(|a| all[a].layer != Some(layer) && within[&a].len() > 1)
        };
        let is_in_one = own.iter().any(|&n| around[n].is_some());
        let unclear: Vec<&Rim> = own.iter().filter(in_two).map(|&n| &all[n].rim).collect();
        // Among dimension lines, what is neither an arrow nor round a number.
        let strange: Vec<&Rim> = (own.iter())
            .filter(|_| dimensioned.contains(layer))
            .map(|&n| &all[n].rim)
            .filter(|rim| rim.corners(gaps[0]) != 3 && !texts.iter().any(|t| rim.is_round(*t)))
            .collect();
        let own: Vec<&Rim> = own.into_iter().map(|n| &all[n].rim).collect();
        let closed: usize = own.iter().map(|r| r.objects.len()).sum();
        let has_open = lines.get(&(layer, true)).map_or(0, Vec::len) > closed;
        let ring = |rim: &&&Rim| {
            let loose = rim.objects.len() > 2 && rim.objects.iter().all(is_line);
            let around = |o: &Outline| {
                o.selected && o.read && (o.layer != Some(layer) || has_open) && holds(&o.rim, rim)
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
            let frame = if dimensions.contains(layer) || round.iter().any(|r| r.is_rough) {
                "Dimensions or the drawing's frame"
            } else if own.len() > round.len() {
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
                "{outline} on layer {name} {go} round {others} other{more}. {frame}: choose Leave out. A plate with holes: choose Cut. Countersinks, grooves or bend lines: choose Mark."
            );
            doubt(&round, reason, text)
        } else if let Some(loose) = loose.get(&(layer, true)).filter(|l| l.others > 0) {
            let others = loose.others;
            let more = if others == 1 { "" } else { "s" };
            let points = loose.curves.iter().flat_map(|c| &c.points).copied();
            let [x0, y0, x1, y1] = nestbolt_core::curves::bounds(&points.collect::<Vec<_>>());
            let dimensions = if own.is_empty() {
                "Dimensions"
            } else {
                "Only dimensions"
            };
            Err(Doubt {
                objects: loose.objects.clone(),
                size: far([x0, y0], [x1, y1]),
                reason: format!("Goes round {others} other{more} but isn't closed."),
                text: format!(
                    "Lines on layer {name} go round {others} outline{more} but don't meet. A plate: close its corners. {dimensions} or the drawing's frame: choose Leave out."
                ),
            })
        } else if !strange.is_empty() {
            let text = format!(
                "Layer {name} has closed shapes among its lines. Parts or holes: choose Cut. Dimensions: choose Leave out."
            );
            doubt(&strange, "Parts or dimensions?".into(), text)
        } else if own.is_empty()
            || says_mark(layer)
            || (says_pocket(layer) && is_in_one)
            || dimensioned.contains(layer)
        {
            Ok(Role::Mark)
        } else if let Some(rim) = own.iter().find(ring) {
            let text = format!(
                "Lines on layer {name} close to a ring inside an outline. Bend lines: choose Mark. An opening: choose Cut."
            );
            doubt(&[*rim], "Its lines close to a ring.".into(), text)
        } else if !unclear.is_empty() && !says_cut(layer) {
            let text = format!(
                "Shapes on layer {name} lie inside others. Parts or holes: choose Cut. Pockets or engravings: choose Mark."
            );
            doubt(&unclear, "Holes or pockets?".into(), text)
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
            withheld: selected.then(|| withheld.remove(layer)).flatten(),
        };
        guesses.insert(layer.to_owned(), guess);
    }
    guesses
}
