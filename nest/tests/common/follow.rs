//! A person who knows what everything in a drawing is, and does what the texts say.
use std::collections::{BTreeMap, BTreeSet};

use nest::*;

use super::*;

pub struct Random(pub u64);

impl Random {
    pub fn within(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        lo + (hi - lo) * ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.within(0.0, n as f64) as usize
    }
    pub fn of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}

/// Objects by their handles: P a plate, H a hole, B a bend or centre line, D a dimension, each with the plate's
/// number; F the frame and G what else the sheet has. `picked` are the plates to nest.
pub struct Sheet {
    pub objects: Vec<Object>,
    pub picked: BTreeSet<usize>,
    pub what: String,
}

pub fn box_of(o: &Object) -> Option<[f64; 4]> {
    let points: Vec<P> = match &o.geometry {
        Geometry::Line { start, end } => vec![*start, *end],
        Geometry::Circle {
            center: [x, y],
            radius,
        } => vec![[x - radius, y - radius], [x + radius, y + radius]],
        Geometry::Polyline { vertices, .. } => vertices.iter().map(|v| [v[0], v[1]]).collect(),
        _ => return None,
    };
    let by =
        |axis: usize, f: fn(f64, f64) -> f64| points.iter().map(|p| p[axis]).reduce(f).unwrap();
    Some([
        by(0, f64::min),
        by(1, f64::min),
        by(0, f64::max),
        by(1, f64::max),
    ])
}

/// The layers in the panel: those of the selection, those with something near it, and those whose
/// outlines go round it.
pub fn listed(objects: &[Object]) -> BTreeSet<String> {
    let chosen = || objects.iter().filter(|o| o.selected);
    let join = |a: [f64; 4], b: [f64; 4]| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    };
    let area = chosen().filter_map(box_of).reduce(join).unwrap();
    let near = |o: &&Object| {
        box_of(o).is_some_and(|b| {
            b[0] <= area[2] && area[0] <= b[2] && b[1] <= area[3] && area[1] <= b[3]
        })
    };
    let mut all: BTreeSet<String> = objects
        .iter()
        .filter(near)
        .map(|o| o.layer.clone())
        .collect();
    let round = proposals(objects)
        .into_iter()
        .filter(|(_, p)| !p.outlines.is_empty());
    all.extend(round.map(|(layer, _)| layer));
    all
}

#[derive(Debug, PartialEq)]
pub enum End {
    Right {
        answers: usize,
        marks: bool,
        told: Option<String>,
    },
    Told(String),
    Silent(String),
    Stuck(String),
    Unlisted(String),
}

/// What comes of doing what the texts say, by a person who knows what everything is.
pub fn followed(sheet: &Sheet) -> End {
    let picked = &sheet.picked;
    let objects = &mut sheet.objects.clone();
    let has = |layer: &str, c: char| {
        sheet
            .objects
            .iter()
            .any(|o| o.layer == layer && o.handle.starts_with(c))
    };
    let mut s = settings(&[]);
    s.sheet = [6000.0, 4000.0];
    let mut answers: BTreeMap<String, Role> = BTreeMap::new();
    let chosen: Vec<Object> = objects.iter().filter(|o| o.selected).cloned().collect();
    let layers: BTreeSet<&String> = chosen.iter().map(|o| &o.layer).collect();
    for (layer, p) in proposals(objects)
        .into_iter()
        .filter(|(l, _)| layers.contains(l))
    {
        let role = p.role.unwrap_or_else(|q| {
            let role = if has(&layer, 'P') || has(&layer, 'H') {
                Role::Cut
            } else if has(&layer, 'B') {
                Role::Mark
            } else {
                Role::LeaveOut
            };
            // Where what it is isn't offered, a mark does no harm.
            let name = ["Cut", "Mark", "Leave out"][role as usize];
            let role = if q.text.contains(&format!("choose {name}")) {
                role
            } else {
                Role::Mark
            };
            answers.insert(layer.clone(), role);
            role
        });
        s.roles.insert(layer, role);
    }
    let mut log = vec![];
    for _ in 0..20 {
        let mut list = listed(objects);
        match prepare(objects, &s) {
            Err(notices) => {
                let text = &notices[0].text;
                log.push(text.clone());
                // Their own bend lines and holes belong to them.
                let is_own = |h: &String| h.starts_with(['B', 'H']);
                if text.contains("Select it too") && notices[0].handles.iter().all(is_own) {
                    for notice in notices.iter().filter(|n| n.text.contains("Select it too")) {
                        let own = objects
                            .iter_mut()
                            .filter(|o| notice.handles.contains(&o.handle) && is_own(&o.handle));
                        own.for_each(|o| o.selected = true);
                    }
                    for (layer, p) in proposals(objects) {
                        let is_new = !s.roles.contains_key(&layer)
                            && objects.iter().any(|o| o.selected && o.layer == layer);
                        if is_new {
                            let role = if has(&layer, 'P') || has(&layer, 'H') {
                                Role::Cut
                            } else {
                                Role::Mark
                            };
                            s.roles.insert(layer, p.role.unwrap_or(role));
                        }
                    }
                    continue;
                }
                let all: BTreeSet<&String> = objects.iter().map(|o| &o.layer).collect();
                // The panel lists what a refusal is about.
                let about = |o: &&Object| notices.iter().any(|n| n.handles.contains(&o.handle));
                list.extend(objects.iter().filter(about).map(|o| o.layer.clone()));
                let named: Vec<&&String> = all
                    .iter()
                    .filter(|l| text.contains(&format!("set {l} to ")))
                    .collect();
                if let Some(layer) = named.iter().find(|l| !list.contains(l.as_str())) {
                    return End::Unlisted(format!("{layer}: {text}"));
                }
                // A frame or dimensions are left out, and so are bend lines if nothing else is offered.
                let way = |l: &&&String| {
                    let offers = |name: &str| text.contains(&format!("set {l} to {name}"));
                    let is_cut = has(l, 'P') || has(l, 'H');
                    if is_cut && offers("Cut") {
                        Some(Role::Cut)
                    } else if !is_cut && has(l, 'B') && offers("Mark") {
                        Some(Role::Mark)
                    } else if !is_cut && offers("Leave out") {
                        Some(Role::LeaveOut)
                    } else {
                        None
                    }
                };
                let next = named.iter().find_map(|l| Some((l.to_string(), way(l)?)));
                match next.filter(|(l, role)| {
                    s.roles.get(l) != Some(role) && !(answers.contains_key(l) && log.len() > 8)
                }) {
                    Some((layer, role)) => {
                        answers.insert(layer.clone(), role);
                        s.roles.insert(layer, role);
                    }
                    None => return End::Stuck(log.join(" | ")),
                }
            }
            Ok(prepared) => {
                let number = |h: &str| {
                    h[1..]
                        .split('_')
                        .next()
                        .and_then(|n| n.parse::<usize>().ok())
                };
                let got: BTreeSet<Vec<&str>> = (0..prepared.parts)
                    .map(|p| {
                        let mut own: Vec<&str> = prepared
                            .members(p)
                            .filter(|h| h.starts_with(['P', 'H']))
                            .collect();
                        own.sort_unstable();
                        own
                    })
                    .collect();
                let want: BTreeSet<Vec<&str>> = picked
                    .iter()
                    .map(|i| {
                        let own = chosen.iter().filter(|o| {
                            o.handle.starts_with(['P', 'H']) && number(&o.handle) == Some(*i)
                        });
                        let mut own: Vec<&str> = own.map(|o| o.handle.as_str()).collect();
                        own.sort_unstable();
                        own
                    })
                    .collect();
                let said = prepared.understood.clone();
                let sentence = said
                    .split_once("holes. ")
                    .or(said.split_once("hole. "))
                    .map(|(_, t)| t.to_owned());
                if got != want {
                    return if sentence.is_some() {
                        End::Told(said)
                    } else {
                        End::Silent(said)
                    };
                }
                // Their own bend lines go along.
                let marks = objects
                    .iter()
                    .filter(|o| o.selected && o.handle.starts_with('B'));
                let mut marks = marks.filter(|o| {
                    !(0..prepared.parts).any(|p| prepared.members(p).any(|h| h == o.handle))
                });
                return End::Right {
                    answers: answers.len(),
                    marks: marks.next().is_none(),
                    told: sentence,
                };
            }
        }
    }
    End::Stuck(log.join(" | "))
}
