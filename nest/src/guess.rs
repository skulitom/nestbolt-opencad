//! The role that a layer probably has, from what is on it. Outlines inside outlines can't be read:
//! a frame round plates, a plate round its holes and a countersink round a hole look alike. So
//! where a layer goes round another one's outlines there is no guess, and the person chooses.
use std::collections::BTreeMap;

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

pub fn guess_roles(objects: &[Object]) -> BTreeMap<String, Role> {
    let guesses = guesses(objects).into_iter();
    guesses.filter_map(|(l, g)| Some((l, g.ok()?))).collect()
}

pub fn proposals(objects: &[Object]) -> BTreeMap<String, Result<Role, Question>> {
    let handle = |&i: &usize| objects[i].handle.clone();
    let question = |d: Doubt| Question {
        outlines: d.objects.iter().map(handle).collect(),
        reason: d.reason,
        text: d.text,
    };
    let guesses = guesses(objects).into_iter();
    guesses.map(|(l, g)| (l, g.map_err(question))).collect()
}

pub fn says_mark(layer: &str) -> bool {
    let layer = layer.to_lowercase().replace("sketch", "");
    MARKS.iter().any(|w| layer.contains(w))
}

/// For each layer with something selected its probable role, or why nobody can say.
pub fn guesses(objects: &[Object]) -> BTreeMap<String, Result<Role, Doubt>> {
    let selected = |i: &usize| objects[*i].selected && !crate::parts::is_result(&objects[*i].layer);
    let selected: Vec<usize> = (0..objects.len()).filter(selected).collect();
    let origin = middle_of(selected.iter().map(|&i| &objects[i].geometry));
    let read = |&i: &usize| {
        let shape = moved_by(&objects[i].geometry, origin)?;
        let [x0, y0, x1, y1] = crate::parts::rough(&shape)?;
        let line = curve(&shape, 1.0, 1e-3 * far([x0, y0], [x1, y1]).max(1e-6))?;
        let is_text = matches!(objects[i].geometry, Geometry::Text { .. });
        (!is_text).then_some((i, line))
    };
    let curves: Vec<(usize, Curve)> = selected.iter().filter_map(read).collect();
    let corners = curves.iter().flat_map(|(_, c)| {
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

    let mut layers: BTreeMap<&str, Vec<(usize, &Curve)>> = BTreeMap::new();
    for &i in &selected {
        layers.entry(&objects[i].layer).or_default();
    }
    for (i, c) in &curves {
        layers.entry(&objects[*i].layer).or_default().push((*i, c));
    }
    let of_layer = |(layer, lines): (&&str, &Vec<_>)| (layer.to_string(), rims(lines, &gaps, 0.1));
    let outlines: BTreeMap<String, Vec<Rim>> = layers.iter().map(of_layer).collect();
    // From left to right, so that only the near ones are looked at.
    let mut all: Vec<(&str, &Rim)> = (outlines.iter())
        .flat_map(|(l, rims)| rims.iter().map(move |r| (l.as_str(), r)))
        .collect();
    all.sort_by(|a, b| a.1.bounds[0].total_cmp(&b.1.bounds[0]));
    let holds = |a: &Rim, b: &Rim| b.width() < a.width() && a.holds(&b.ring, b.bounds, gaps[0]);
    let inside = |rim: &Rim, layer: &str| -> Vec<&Rim> {
        let first = all.partition_point(|(_, r)| r.bounds[0] < rim.bounds[0] - gaps[0]);
        let near = all[first..].iter();
        near.take_while(|(_, r)| r.bounds[0] <= rim.bounds[2])
            .filter(|(l, r)| *l != layer && holds(rim, r))
            .map(|(_, r)| *r)
            .collect()
    };
    let is_line = |i: &usize| matches!(objects[*i].geometry, Geometry::Line { .. });
    let guess = |(layer, own): (&String, &Vec<Rim>)| {
        let (mut round, mut others): (Vec<&Rim>, usize) = (vec![], 0);
        for rim in own {
            let mut held = inside(rim, layer);
            if held.is_empty() {
                continue;
            }
            round.push(rim);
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
        let closed: usize = own.iter().map(|r| r.objects.len()).sum();
        let has_open = layers[layer.as_str()].len() > closed;
        let ring = |rim: &&Rim| {
            let loose = rim.objects.len() > 2 && rim.objects.iter().all(is_line);
            let around = |(l, r): &(&str, &Rim)| (*l != layer || has_open) && holds(r, rim);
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
        let guess = if !round.is_empty() {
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
            let (first, rest) = go.split_at(1);
            let reason = format!("{}{rest} round {others} other{more}.", first.to_uppercase());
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
            doubt(&[rim], "Its lines close to a ring.".into(), text)
        } else {
            Ok(Role::Cut)
        };
        (layer.clone(), guess)
    };
    outlines.iter().map(guess).collect()
}
