//! Lines that go round something: closed ones, and ones that nearly close.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::loose::Inner;
use crate::shape::{Curve, JOIN, P, area, far, lies};

/// Ends this far apart, in mm, may still be meant to meet.
pub const GAPS: [f64; 4] = [JOIN, 0.1, 1.0, 5.0];

/// The sides of a plate whose corners were not drawn end this far apart. Dimensions fork there.
pub const CORNERS: [f64; 4] = [5.0, 10.0, 20.0, 40.0];

#[derive(Clone)]
pub struct Rim {
    pub objects: Vec<usize>,
    pub ring: Vec<P>,
    pub bounds: [f64; 4],
    /// Lines whose ends are too far apart to be meant to meet, as far as anybody can tell: a field
    /// between dimensions looks like that too.
    pub is_rough: bool,
    /// More than two ends meet somewhere in it, and its ring is only the box round it.
    pub is_net: bool,
    /// Such a net, but with its loose ends off it is one ring: a plate with a line at a corner.
    pub is_ring: bool,
}

impl Rim {
    pub fn new(mut objects: Vec<usize>, ring: Vec<P>) -> Self {
        objects.sort_unstable();
        Self {
            objects,
            bounds: nestbolt_core::curves::bounds(&ring),
            ring,
            is_rough: false,
            is_net: false,
            is_ring: false,
        }
    }

    pub fn rough(objects: Vec<usize>, ring: Vec<P>) -> Self {
        Self {
            is_rough: true,
            ..Self::new(objects, ring)
        }
    }

    /// Something that can't be read, by the box round it.
    pub fn of_box(object: usize, [x0, y0, x1, y1]: [f64; 4]) -> Self {
        Self::new(vec![object], vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
    }

    pub fn holds(&self, ring: &[P], bounds: [f64; 4], band: f64) -> bool {
        let [x0, y0, x1, y1] = self.bounds;
        let within = bounds[0] >= x0 - band
            && bounds[1] >= y0 - band
            && bounds[2] <= x1 + band
            && bounds[3] <= y1 + band;
        within && {
            let l = lies(&closed_path(ring), &self.ring, band);
            l.inside && !l.outside
        }
    }

    /// Many ends that all but meet: dimensions, as far as anybody can tell.
    pub fn is_tangle(&self) -> bool {
        self.is_net && self.is_rough
    }

    /// How many corners it has: three for an arrow.
    pub fn corners(&self, within: f64) -> usize {
        let next = self.ring.iter().cycle().skip(1);
        let pairs = self.ring.iter().zip(next);
        pairs.filter(|(a, b)| far(**a, **b) > within).count()
    }

    pub fn is_round(&self, p: P) -> bool {
        let [x0, y0, x1, y1] = self.bounds;
        (x0..=x1).contains(&p[0]) && (y0..=y1).contains(&p[1])
    }

    pub fn inner(&self) -> Inner<'_> {
        Inner {
            ring: &self.ring,
            bounds: self.bounds,
        }
    }

    pub fn width(&self) -> f64 {
        let [x0, y0, x1, y1] = self.bounds;
        far([x0, y0], [x1, y1])
    }
}

pub fn closed_path(ring: &[P]) -> Vec<P> {
    ring.iter().chain(ring.first()).copied().collect()
}

/// The number of the point that each point stands for, those `within` reach being one.
pub fn joined(points: &[P], within: f64) -> Vec<usize> {
    let cell = |p: P| p.map(|v| (v / within).floor() as i64);
    let mut cells: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    let mut of: Vec<usize> = (0..points.len()).collect();
    for (i, &p) in points.iter().enumerate() {
        let [x, y] = cell(p);
        for (a, b) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
            let near = [x.wrapping_add(a), y.wrapping_add(b)];
            for &j in cells.get(&near).into_iter().flatten() {
                if far(points[j], p) <= within {
                    let (a, b) = (root(&mut of, i), root(&mut of, j));
                    of[a.max(b)] = a.min(b);
                }
            }
        }
        cells.entry([x, y]).or_default().push(i);
    }
    (0..points.len()).map(|i| root(&mut of, i)).collect()
}

pub fn root(of: &mut [usize], mut i: usize) -> usize {
    while of[i] != i {
        of[i] = of[of[i]];
        i = of[i];
    }
    i
}

/// Open lines that lead from one to the next.
pub struct Chains {
    /// The point at each line's two ends.
    pub ends: Vec<[usize; 2]>,
    /// The lines that end at each point.
    at: BTreeMap<usize, Vec<usize>>,
    pub chains: Vec<Vec<usize>>,
}

pub fn chains(curves: &[&Curve], within: f64) -> Chains {
    let points: Vec<P> = curves.iter().flat_map(|c| c.ends()).collect();
    let point = joined(&points, within);
    let ends: Vec<[usize; 2]> = point.chunks(2).map(|e| [e[0], e[1]]).collect();
    let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut of: Vec<usize> = (0..points.len()).collect();
    for (i, &[a, b]) in ends.iter().enumerate() {
        at.entry(a).or_default().push(i);
        at.entry(b).or_default().push(i);
        let (a, b) = (root(&mut of, a), root(&mut of, b));
        of[a.max(b)] = a.min(b);
    }
    let mut chains: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, e) in ends.iter().enumerate() {
        chains.entry(root(&mut of, e[0])).or_default().push(i);
    }
    let chains = chains.into_values().collect();
    Chains { ends, at, chains }
}

impl Chains {
    /// How many ends meet at a point.
    pub fn meeting(&self, point: usize) -> usize {
        self.at[&point].len()
    }

    /// The points along a chain without forks, from one of its ends to the other.
    fn walk(&self, chain: &[usize], curves: &[&Curve]) -> Vec<P> {
        let points = chain.iter().flat_map(|&i| self.ends[i]);
        let loose = points.into_iter().find(|&p| self.meeting(p) == 1);
        let mut here = loose.unwrap_or(self.ends[chain[0]][0]);
        let (mut path, mut done) = (vec![], BTreeSet::new());
        while let Some(&i) = self.at[&here].iter().find(|i| !done.contains(*i)) {
            done.insert(i);
            let points = curves[i].points.iter().copied();
            if self.ends[i][0] == here {
                path.extend(points);
                here = self.ends[i][1];
            } else {
                path.extend(points.rev());
                here = self.ends[i][0];
            }
        }
        path
    }

    /// The box round what is left of a net when its loose ends are taken off, and whether that is
    /// one ring.
    fn net(&self, chain: &[usize], curves: &[&Curve]) -> Option<(Vec<P>, bool)> {
        let (left, _) = self.without_loose_ends(chain.to_vec(), curves);
        let points: Vec<P> = left
            .iter()
            .flat_map(|&i| curves[i].points.clone())
            .collect();
        let [x0, y0, x1, y1] = nestbolt_core::curves::bounds(&points);
        let ring = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        // A line so short that its ends are one point is no piece of a ring, but it may be a side of
        // a small plate: the box is round it too.
        let is_long =
            |i: &usize| curves[*i].points.len() > 2 || self.ends[*i][0] != self.ends[*i][1];
        let long = chain.iter().copied().filter(is_long).collect();
        let (left, meeting) = self.without_loose_ends(long, curves);
        // All of it still hangs together, so if no more than two ends meet anywhere it is one ring.
        let is_ring = !left.is_empty() && meeting.values().all(|&ends| ends <= 2);
        (!points.is_empty()).then_some((ring, is_ring))
    }

    /// The lines that are left, and how many of their ends meet at each point.
    fn without_loose_ends(
        &self,
        mut left: Vec<usize>,
        curves: &[&Curve],
    ) -> (Vec<usize>, BTreeMap<usize, usize>) {
        // The same line twice goes round nothing.
        let mut straight = BTreeSet::new();
        left.retain(|&i| {
            let [a, b] = self.ends[i];
            curves[i].points.len() > 2 || straight.insert((a.min(b), a.max(b)))
        });
        let mut meeting: BTreeMap<usize, usize> = BTreeMap::new();
        for p in left.iter().flat_map(|&i| self.ends[i]) {
            *meeting.entry(p).or_default() += 1;
        }
        loop {
            let before = left.len();
            left.retain(|&i| {
                let stays = self.ends[i].iter().all(|p| meeting[p] > 1);
                if !stays {
                    let lose = |p| *meeting.entry(p).or_default() -= 1;
                    self.ends[i].into_iter().for_each(lose);
                }
                stays
            });
            if left.len() == before {
                return (left, meeting);
            }
        }
    }
}

/// The lines that close to a ring by themselves, each end meeting one other and no more.
pub fn ringed(curves: &[(usize, &Curve)], within: f64) -> BTreeSet<usize> {
    let open: Vec<(usize, &Curve)> = (curves.iter().copied())
        .filter(|(_, c)| c.points.len() > 1 && !c.closed && !c.is_dot())
        .collect();
    let shapes: Vec<&Curve> = open.iter().map(|(_, c)| *c).collect();
    let lines = chains(&shapes, within);
    let is_ring = |chain: &&Vec<usize>| {
        let mut ends = chain.iter().flat_map(|&n| lines.ends[n]);
        ends.all(|p| lines.meeting(p) == 2) && area(&lines.walk(chain, &shapes)) > within * JOIN
    };
    let rings = lines.chains.iter().filter(is_ring);
    rings.flatten().map(|&n| open[n].0).collect()
}

/// `gaps`: how far apart ends may be that are meant to meet, from fine to coarse, two of them at
/// least: beyond the second an outline is rough. `open`: what
/// share of its length may be missing from a line that still counts as going round.
pub fn rims(curves: &[(usize, &Curve)], gaps: &[f64], open: f64) -> Vec<Rim> {
    let (closed, mut left): (Vec<_>, Vec<_>) = curves
        .iter()
        .copied()
        .filter(|(_, c)| c.points.len() > 1 && !c.is_dot())
        .partition(|(_, c)| c.closed);
    let mut found: Vec<Rim> = closed
        .into_iter()
        .map(|(i, c)| Rim::new(vec![i], c.points[1..].to_vec()))
        .collect();
    let passes = gaps.iter().map(|g| (*g, 0.0));
    for (gap, share) in passes.chain(gaps.last().map(|g| (*g, open))) {
        let shapes: Vec<&Curve> = left.iter().map(|(_, c)| *c).collect();
        let lines = chains(&shapes, gap);
        let mut taken = vec![false; left.len()];
        for chain in &lines.chains {
            let mut points = chain.iter().flat_map(|&i| lines.ends[i]);
            let is_net = points.any(|p| lines.meeting(p) > 2);
            let net = is_net.then(|| lines.net(chain, &shapes)).flatten();
            let is_ring = net.as_ref().is_some_and(|(_, is_ring)| *is_ring);
            let ring = if is_net {
                net.map(|(ring, _)| ring)
            } else {
                let path = lines.walk(chain, &shapes);
                let length: f64 = path.windows(2).map(|w| far(w[0], w[1])).sum();
                let missing = far(path[0], path[path.len() - 1]);
                (missing <= gap.max(share * length)).then_some(path)
            };
            // A line there and back goes round nothing.
            let Some(ring) = ring.filter(|r| r.len() > 2 && area(r) > gap * JOIN) else {
                continue;
            };
            let objects = chain.iter().map(|&i| left[i].0).collect();
            found.push(Rim {
                is_rough: gap > gaps[1],
                is_net,
                is_ring,
                ..Rim::new(objects, ring)
            });
            chain.iter().for_each(|&i| taken[i] = true);
        }
        let mut taken = taken.into_iter();
        left.retain(|_| !taken.next().unwrap_or(false));
    }
    found
}
