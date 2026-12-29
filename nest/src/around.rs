//! What goes round what. Geometry alone can't tell a frame from a plate or a countersink from a
//! hole, and a hole whose plate is taken for something else would be nested as a part: so
//! wherever that could be, the person is asked.
use std::collections::{BTreeMap, BTreeSet};

use crate::guess::guesses;
use crate::parts::{Drawing, Found, Nested, Trouble, apart, going, is_result, list, short};
use crate::rims::{self, GAPS, Rim, closed_path};
use crate::shape::{Curve, P, area, far, lies};
use crate::{Geometry, Notice, Object, Role};

fn capital(mut text: String) -> String {
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    text
}

/// Outlines round parts and those parts, by layer and what is wrong with it.
type Grouped = BTreeMap<(String, &'static str), (Vec<Vec<usize>>, BTreeSet<usize>)>;

impl Drawing<'_> {
    /// Selected layers that nobody has given a role, with what they may be.
    pub fn undecided(&self) -> Vec<Notice> {
        let missing = |i: &usize| {
            let o = &self.objects[*i];
            o.selected && !is_result(&o.layer) && self.role(*i).is_none()
        };
        let missing: Vec<usize> = (0..self.objects.len()).filter(missing).collect();
        if missing.is_empty() {
            return vec![];
        }
        let mut guesses = guesses(self.objects);
        let layers: BTreeSet<&String> = missing.iter().map(|&i| &self.objects[i].layer).collect();
        let ask = |layer: &String| match guesses.remove(layer).map(|g| g.role) {
            Some(Err(doubt)) => (doubt.size, self.about(&doubt.objects, doubt.text)),
            _ => {
                let on_it: Vec<usize> = (missing.iter().copied())
                    .filter(|&i| &self.objects[i].layer == layer)
                    .collect();
                let text = format!(
                    "Layer {layer} has no role yet. Outlines and holes: choose Cut. What only goes along with a part: choose Mark. Anything else: choose Leave out."
                );
                (0.0, self.about(&on_it, text))
            }
        };
        // The largest first: with a frame out of the way the others are easier to answer.
        let mut asked: Vec<(f64, Notice)> = layers.into_iter().map(ask).collect();
        asked.sort_by(|a, b| b.0.total_cmp(&a.0));
        asked.into_iter().map(|(_, notice)| notice).collect()
    }

    /// Cut outlines inside holes, which nobody can read: each thing they may be has its own way out.
    pub fn too_deep(&self, nested: &Nested) -> Vec<Trouble> {
        let Nested { loops, parent } = nested;
        let (mut inner, mut holes, mut outer) = (vec![], BTreeSet::new(), BTreeSet::new());
        for (i, hole) in parent.iter().enumerate() {
            if let Some(hole) = *hole
                && let Some(plate) = parent[hole]
                && parent[plate].is_none()
            {
                inner.push(i);
                holes.insert(hole);
                outer.insert(plate);
            }
        }
        if inner.is_empty() {
            return vec![];
        }
        let objects = |loops_of: Vec<usize>| -> Vec<usize> {
            let mut objects: Vec<usize> = loops_of
                .into_iter()
                .flat_map(|l| loops[l].objects.clone())
                .collect();
            objects.sort_unstable();
            objects
        };
        let beside = (0..loops.len()).filter(|i| parent[*i].is_none() && !outer.contains(i));
        let beside = objects(beside.collect());
        let one = inner.len() == 1;
        let (inner, holes) = (objects(inner), objects(holes.into_iter().collect()));
        let outer = objects(outer.into_iter().collect());
        let layer = |o: &[usize], needed: &[&[usize]]| {
            self.own_layer(o, &needed.concat().into_iter().collect())
        };
        let mut ways = vec![];
        // Each thing that it may be by its own way out. What needs one word to change comes first.
        let roots = loops.iter().filter(|l| outer.contains(&l.objects[0]));
        let single = roots.count() == 1;
        let others = [&inner[..], &holes, &beside].concat().into_iter().collect();
        let frame = self.leave_frame(&outer, &others);
        let sure = single && self.own_layer(&outer, &others).is_some();
        if sure {
            ways.push(frame.clone());
        }
        let both = [&inner[..], &holes].concat();
        if let Some(sinks) = layer(&holes, &[&inner, &outer, &beside]) {
            ways.push(format!("Countersinks or grooves: set {sinks} to Mark."));
        } else {
            let letters = layer(&both, &[&outer, &beside]);
            ways.extend(letters.map(|l| format!("An engraving: set {l} to Mark.")));
            let rings = short(holes.iter().map(|&i| self.name(i)));
            let own = "to a layer of its own and set that to Mark";
            ways.push(format!("A countersink or groove: move {rings} {own}."));
            if letters.is_none() {
                ways.push(format!("An engraving: move all of it {own}."));
            }
        }
        if single && !sure {
            ways.push(frame);
        }
        let (lie, it) = if one { ("lies", "it") } else { ("lie", "them") };
        ways.push(format!("A part: move {it} out."));
        let names = short(inner.iter().map(|&i| self.name(i)));
        let head = format!("{names} on {} {lie} inside a hole.", self.layers(&inner));
        // The panel has room for three lines; what is less likely comes in a second notice.
        let mut texts = vec![capital(head)];
        for way in ways {
            let last = texts.len() - 1;
            if texts.len() > 1 || texts[0].len() + way.len() < 170 {
                texts[last] += &format!(" {way}");
            } else {
                texts.push(format!("Or it is something else. {way}"));
            }
        }
        let say = |text| Trouble {
            first: true,
            ..self.trouble(&inner, text)
        };
        texts.into_iter().map(say).collect()
    }

    /// What isn't going along and goes round parts: they are holes then, or it is the drawing's
    /// frame. Only one that the person leaves out may stay, and then that is said.
    pub fn enclosed(
        &self,
        found: &[Found],
        twice: &BTreeMap<usize, usize>,
        inside: &BTreeSet<usize>,
        band: f64,
    ) -> Result<Vec<Notice>, Vec<Notice>> {
        let mut needed: BTreeSet<usize> = going(found).collect();
        let is_text = |i: &usize| matches!(self.objects[*i].geometry, Geometry::Text { .. });
        let left_out = |i: usize| self.role(i) == Some(Role::LeaveOut);
        let rims_of = |of: &dyn Fn(usize) -> bool| {
            let lines: Vec<(usize, &Curve)> = (0..self.objects.len())
                .filter(|i| of(*i) && !is_text(i))
                .filter_map(|i| Some((i, self.curves[i].as_ref()?)))
                .collect();
            let boxes = (0..self.objects.len())
                .filter(|i| of(*i))
                .filter_map(|i| Some(Rim::of_box(i, self.box_of_unread(i)?)));
            let mut rims = rims::rims(&lines, &GAPS, 0.5);
            rims.extend(boxes);
            rims
        };
        // Each layer by itself too: an older line of another one may end on an outline's joint.
        let on_layer = |layer: &str| rims_of(&|i| self.objects[i].layer == layer);
        let left = (self.settings.roles.iter()).filter(|(_, role)| **role == Role::LeaveOut);
        let left: BTreeMap<&str, Vec<Rim>> = left
            .map(|(layer, _)| (layer.as_str(), on_layer(layer)))
            .collect();
        let mut around: Vec<(Rim, Vec<usize>)> = vec![];
        for is_left in [false, true] {
            let stays = |i: usize| {
                left_out(i) == is_left && !needed.contains(&i) && !twice.contains_key(&i)
            };
            let mut rims = rims_of(&stays);
            if is_left {
                let own = left.values().flatten().cloned();
                rims.extend(own);
                rims.sort_by(|a, b| a.objects.cmp(&b.objects));
                rims.dedup_by(|a, b| a.objects == b.objects);
            }
            let mut held: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for (p, part) in found.iter().enumerate() {
                let holds = |r: &usize| rims[*r].holds(&part.outer.ring, part.outer.bounds, band);
                let mut round: Vec<usize> = (0..rims.len()).filter(holds).collect();
                if !is_left {
                    // Only the outermost: with that put right the others are seen in another light.
                    let wide = |a: &usize, b: &usize| rims[*a].width().total_cmp(&rims[*b].width());
                    round = round.into_iter().max_by(wide).into_iter().collect();
                }
                for r in round {
                    held.entry(r).or_default().push(p);
                }
            }
            around.extend(held.into_iter().map(|(r, parts)| (rims[r].clone(), parts)));
        }
        needed.extend(inside);
        let in_a_part = |rim: &&Rim| {
            let near = |f: &&Found| !apart(f.outer.bounds, rim.bounds, band);
            let path = closed_path(&rim.ring);
            let mut near = found.iter().filter(near);
            near.any(|f| lies(&path, &f.outer.ring, band).inside)
        };
        // What the layers that are left out have inside parts.
        let mut behind: BTreeMap<&str, Vec<&Rim>> = (left.iter())
            .map(|(layer, rims)| (*layer, rims.iter().filter(in_a_part).collect()))
            .collect();
        // An outline on several of them counts for one.
        let together = rims_of(&left_out);
        let alone: BTreeSet<usize> = left
            .values()
            .flatten()
            .flat_map(|r| r.objects.clone())
            .collect();
        let is_new = |r: &&Rim| !r.objects.iter().any(|i| alone.contains(i));
        for rim in together.iter().filter(is_new).filter(in_a_part) {
            let layer = self.objects[rim.objects[0]].layer.as_str();
            behind.entry(layer).or_default().push(rim);
        }
        let in_parts = |ring: &[usize]| {
            let points = |&i: &usize| Some(&self.curves[i].as_ref()?.points);
            let lines: Vec<&Vec<P>> = ring.iter().filter_map(points).collect();
            let inside = |f: &Found| lines.iter().all(|l| lies(l, &f.outer.ring, band).inside);
            found.iter().any(inside)
        };
        let mut wrong = self.mixed_rings(in_parts);
        if !around.is_empty() {
            let mut all = rims_of(&|_| true);
            let layers: BTreeSet<&String> = self.objects.iter().map(|o| &o.layer).collect();
            all.extend(layers.into_iter().flat_map(|l| on_layer(l)));
            wrong.extend(self.half_left_out(&around, &behind, &all, band));
        }
        let (mut asked, mut said) = (Grouped::new(), Grouped::new());
        for (rim, parts) in around {
            let first = rim.objects[0];
            let Object {
                layer, selected, ..
            } = &self.objects[first];
            let state =
                if self.curves[first].is_none() && (!left_out(first) || self.is_drawn(first)) {
                    "can't be read"
                } else if left_out(first) {
                    ""
                } else if is_result(layer) {
                    "from an earlier nest"
                } else if *selected {
                    "not set to Cut"
                } else {
                    "not selected"
                };
            let to = if state.is_empty() {
                &mut said
            } else {
                &mut asked
            };
            let (objects, all) = to.entry((layer.clone(), state)).or_default();
            objects.push(rim.objects);
            all.extend(parts);
        }
        let lie = |parts: &BTreeSet<usize>| match parts.len() {
            1 => "1 part lies".into(),
            n => format!("{n} parts lie"),
        };
        wrong.extend(asked.into_iter().map(|((_, state), (outlines, parts))| {
            let mut objects = outlines.concat();
            objects.sort_unstable();
            let frame = self.leave_frame(&objects, &needed);
            // Marks on parts would become holes in them.
            let cut = self
                .own_layer(&objects, &needed)
                .map_or("move it to a layer that is set to Cut".into(), |layer| {
                    format!("set {layer} to Cut")
                });
            let way = match state {
                "from an earlier nest" => "Erase that nest, or move the parts away from it.".into(),
                "can't be read" if self.is_drawn(objects[0]) => self.mend(objects[0]) + ".",
                "can't be read" => {
                    format!("A plate: {}. {frame}", self.mend(objects[0]).to_lowercase())
                }
                "not selected" => {
                    format!("A plate: select it too. {frame} Or move the parts out of it.")
                }
                _ => format!("A plate: {cut}. {frame} Or move the parts out of it."),
            };
            let text = format!(
                "{} inside {} ({state}). {way}",
                lie(&parts),
                self.names(&objects)
            );
            self.about(&objects, text)
        }));
        if !wrong.is_empty() {
            return Err(wrong);
        }
        let say = |((layer, _), (outlines, parts)): (_, (Vec<Vec<usize>>, _))| {
            let layer: String = layer;
            let what = match outlines.len() {
                1 => format!("inside an outline on layer {layer} that is left out."),
                _ => format!("inside outlines on layer {layer} that are left out."),
            };
            let mut objects = outlines.concat();
            objects.sort_unstable();
            self.about(&objects, format!("{} {what}", lie(&parts)))
        };
        let stay = |(layer, rims): (&str, Vec<&Rim>)| {
            let objects: Vec<usize> = rims.iter().flat_map(|r| r.objects.clone()).collect();
            let text = match rims.len() {
                1 => format!("1 outline inside your parts is left out (layer {layer})."),
                n => format!("{n} outlines inside your parts are left out (layer {layer})."),
            };
            self.about(&objects, text)
        };
        let behind = behind.into_iter().filter(|(_, rims)| !rims.is_empty());
        Ok(said.into_iter().map(say).chain(behind.map(stay)).collect())
    }

    /// Rings whose pieces have different roles: half a hole would stay behind or become a mark.
    pub fn mixed_rings(&self, of_interest: impl Fn(&[usize]) -> bool) -> Vec<Notice> {
        let gaps = [GAPS[0], GAPS[1]];
        let mut by_role: BTreeMap<Option<u8>, Vec<(usize, &Curve)>> = BTreeMap::new();
        for (i, curve) in self.curves.iter().enumerate() {
            let Some(curve) = curve.as_ref().filter(|c| !c.closed && c.points.len() > 1) else {
                continue;
            };
            let role = self.role(i).map(|r| r as u8);
            by_role.entry(role).or_default().push((i, curve));
        }
        if by_role.len() < 2 {
            return vec![];
        }
        // What closes among lines of one role is whole.
        let mut left = vec![];
        for lines in by_role.values() {
            let whole = rims::rims(lines, &gaps, 0.0).into_iter();
            let whole: BTreeSet<usize> = whole.flat_map(|r| r.objects).collect();
            left.extend(lines.iter().copied().filter(|(i, _)| !whole.contains(i)));
        }
        // Two lines side by side go round nothing.
        let is_wide = |r: &Rim| {
            let path = closed_path(&r.ring);
            let length: f64 = path.windows(2).map(|w| far(w[0], w[1])).sum();
            area(&r.ring) > gaps[1] * length
        };
        let rings = rims::rims(&left, &gaps, 0.0).into_iter().filter(is_wide);
        let rings = rings.map(|r| r.objects);
        let say = |ring: Vec<usize>| {
            let layers: BTreeSet<&str> = (ring.iter())
                .map(|&i| self.objects[i].layer.as_str())
                .collect();
            let layers = list(layers.into_iter().map(str::to_owned));
            let names = list(ring.iter().map(|&i| self.name(i)));
            let text = format!(
                "A closed ring lies on layers {layers}, which have different roles: {names}. Put all of it on one layer: a hole on Cut, an engraving on Mark."
            );
            self.about(&ring, text)
        };
        rings.filter(|r| of_interest(r)).map(say).collect()
    }

    /// A layer may be left out for the sake of the drawing's frame, and then for nothing else: what
    /// goes round parts must be the outermost of all, and no outline of the layer may lie in a part.
    fn half_left_out(
        &self,
        around: &[(Rim, Vec<usize>)],
        behind: &BTreeMap<&str, Vec<&Rim>>,
        all: &[Rim],
        band: f64,
    ) -> Vec<Notice> {
        let left_out = |r: &&Rim| self.role(r.objects[0]) == Some(Role::LeaveOut);
        let mut layers: BTreeMap<&str, Vec<&Rim>> = BTreeMap::new();
        for rim in around.iter().map(|(r, _)| r).filter(left_out) {
            let layer = self.objects[rim.objects[0]].layer.as_str();
            layers.entry(layer).or_default().push(rim);
        }
        let is_inner = |rim: &Rim| {
            let mut wider = all.iter().filter(|o| o.width() > rim.width());
            wider.any(|o| o.holds(&rim.ring, rim.bounds, band))
        };
        let check = |(layer, round): (&str, Vec<&Rim>)| {
            let (inner, frame): (Vec<&Rim>, Vec<&Rim>) =
                round.into_iter().partition(|r| is_inner(r));
            let holes = &behind[layer][..];
            let count = inner.len() + holes.len();
            if count == 0 {
                return None;
            }
            let more = if count == 1 { "" } else { "s" };
            // One line alone round everything may be the inner one of a frame.
            let single = inner.len() == 1 && holes.is_empty();
            let text = match (frame.is_empty(), single) {
                (true, true) => format!(
                    "Layer {layer} is left out, but another outline goes round the one on it. A plate: set {layer} to Cut. The drawing's frame: erase the outline round it."
                ),
                (true, false) => format!(
                    "Layer {layer} is left out and holds {count} outline{more} of your parts. Set {layer} to Cut."
                ),
                (false, single) => {
                    let double = if single {
                        " If it is a frame of two lines: erase the inner one."
                    } else {
                        ""
                    };
                    format!(
                        "Layer {layer} holds the frame and also {count} outline{more} of your parts. Move the frame to a layer of its own, leave out that one, and set {layer} to Cut.{double}"
                    )
                }
            };
            let outlines = inner.iter().chain(holes);
            let mut objects: Vec<usize> = outlines.flat_map(|r| r.objects.clone()).collect();
            objects.sort_unstable();
            objects.dedup();
            Some(self.about(&objects, text))
        };
        layers.into_iter().filter_map(check).collect()
    }

    /// Texts that leave the part they go with, or reach into one that they don't go with.
    pub fn long_texts(&self, found: &[Found], band: f64) -> Vec<Notice> {
        let mut of: BTreeMap<usize, usize> = BTreeMap::new();
        for (p, f) in found.iter().enumerate() {
            of.extend(f.others.iter().map(|&i| (i, p)));
        }
        type Texts = BTreeMap<usize, Vec<usize>>;
        let (mut out, mut into) = (Texts::new(), Texts::new());
        for i in 0..self.objects.len() {
            let Some(path) = self.text_path(i) else {
                continue;
            };
            let bounds = nestbolt_core::curves::bounds(&path);
            let on = |p: usize| {
                let outer = &found[p].outer;
                (!apart(outer.bounds, bounds, band)).then(|| lies(&path, &outer.ring, band))
            };
            if let Some(&p) = of.get(&i) {
                if on(p).is_none_or(|l| l.outside) {
                    out.entry(p).or_default().push(i);
                }
            } else if self.role(i) != Some(Role::LeaveOut)
                && !is_result(&self.objects[i].layer)
                && let Some(p) = (0..found.len()).find(|&p| on(p).is_some_and(|l| l.inside))
            {
                into.entry(p).or_default().push(i);
            }
        }
        let say = |(p, i): (usize, Vec<usize>), one: &str, more: &str| {
            let what = if i.len() == 1 { one } else { more };
            let names = self.names(&i);
            let text = capital(format!("{names} {what} part {}.", p + 1));
            self.about(&i, text)
        };
        let out = out.into_iter().map(|t| say(t, "runs out of", "run out of"));
        let into = into.into_iter();
        let into = into.map(|t| {
            say(
                t,
                "lies on, but does not go with,",
                "lie on, but do not go with,",
            )
        });
        out.chain(into).collect()
    }
}
