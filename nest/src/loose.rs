//! Loose lines that go round outlines without meeting, like a plate drawn without its corners.
//! Taken for marks they would leave its holes behind as parts.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::rims::chains;
use crate::shape::{Curve, P, far, inside_of, lies, without};

/// The full turn, in steps of about half a degree, and in words of 64 of them.
const TURN: usize = 64 * WORDS;
const WORDS: usize = 12;

/// What the lines have to cover of it, seen from the middle of an outline: more than half. From
/// inside a plate that lacks one side they do, but for its very edge. The dimensions on two sides
/// of a plate that meet at a corner cover half of it at most.
const HALF: usize = TURN / 2;

/// Two lines at right angles, like the dimensions of a group of plates, cover three quarters at
/// most. Up to there it takes a third side as well, which covers this much more.
const CORNER: usize = TURN * 3 / 4;
const THIRD: usize = TURN / 100;

/// The lines reach further than the outline all round, by this share of its size: its dimensions
/// on two opposite sides, or on three, end where it does.
const FURTHER: f64 = 0.01;

/// Lines count if they are at least this share of the outline's size, unlike the ticks of a
/// dimension, and no further away than this many times their own length: beyond that they cover
/// less than five degrees.
const SHORT: f64 = 0.2;
const REACH: f64 = 12.0;

/// What has to be left of the turn without the stretches that lie in other outlines: two sides of
/// a plate leave more, and the bend lines of another plate nothing.
const LEFT: usize = TURN / 4;

type Edge = [P; 2];

/// An outline that may have lines round it.
#[derive(Clone, Copy)]
pub struct Inner<'a> {
    pub ring: &'a [P],
    pub bounds: [f64; 4],
}

fn size([x0, y0, x1, y1]: [f64; 4]) -> f64 {
    far([x0, y0], [x1, y1])
}

fn middle([x0, y0, x1, y1]: [f64; 4]) -> P {
    [(x0 + x1) / 2.0, (y0 + y1) / 2.0]
}

/// Lines that lead from one to the next, their points on a grid of a hundredth of their size: so
/// a curve of many points has few, and lines that all but coincide do.
struct Chain {
    edges: Vec<Edge>,
    middle: P,
    size: f64,
}

/// Those that the lines go round. None of them lies in another one.
pub fn gone_round(lines: &[&Curve], inner: &[Inner], band: f64) -> Vec<usize> {
    let lines = past(lines, inner, band);
    let chains = chains_of(&lines, band);
    let hull = hull(lines.iter().flat_map(|l| l.points.clone()).collect());
    let near = Near::new(&chains);
    let goes_round = |n: &usize| {
        let Inner { ring, bounds } = inner[*n];
        let by = FURTHER * size(bounds) + band;
        let is_within = |p: &P| is_in(&hull, *p, by);
        corners(ring).iter().all(is_within) && near.go_round(bounds)
    };
    (0..inner.len()).filter(goes_round).collect()
}

/// Whether a good part of the lines that go `round` some outlines is left without the stretches
/// that lie in `others`. This never tells whether they go round, only whose they may be.
pub fn are_left(
    lines: &[&Curve],
    inner: &[Inner],
    round: &[usize],
    others: &[Inner],
    band: f64,
) -> bool {
    let others = Sorted::new(others);
    let left = past(lines, inner, band);
    let left: Vec<Curve> = left.iter().flat_map(|l| others.cut(l, band)).collect();
    let chains = chains_of(&left.iter().collect::<Vec<_>>(), band);
    let near = Near::new(&chains);
    let is_left = |n: &usize| near.turn(inner[*n].bounds).0.covered() > LEFT;
    round.iter().any(is_left)
}

/// What runs through an outline, like a centre line or a bend line, goes round nothing.
fn past<'a>(lines: &[&'a Curve], inner: &[Inner], band: f64) -> Vec<&'a Curve> {
    let outlines = Sorted::new(inner);
    let past = |l: &&Curve| {
        !outlines
            .near(l)
            .any(|o| lies(&l.points, o.ring, band).inside)
    };
    lines.iter().copied().filter(past).collect()
}

fn chains_of(lines: &[&Curve], band: f64) -> Vec<Chain> {
    let mut known = HashSet::new();
    (chains(lines, band).chains.iter())
        .filter_map(|chain| chain_of(chain.iter().map(|&n| lines[n]), &mut known))
        .collect()
}

/// `None` if another one lies there.
fn chain_of<'a>(
    lines: impl Iterator<Item = &'a Curve>,
    known: &mut HashSet<(i32, BTreeSet<[i64; 4]>)>,
) -> Option<Chain> {
    let edges = |l: &'a Curve| l.points.windows(2).map(|w| [w[0], w[1]]);
    let edges: Vec<Edge> = lines.flat_map(edges).collect();
    let bounds = nestbolt_core::curves::bounds(&edges.concat());
    let class = class(size(bounds));
    let step = 2_f64.powi(class - 6);
    let on_grid = |[a, b]: &Edge| {
        let [a, b] = [a, b].map(|p| p.map(|v| (v / step).round() as i64));
        let (a, b) = (a.min(b), a.max(b));
        (a != b).then_some([a[0], a[1], b[0], b[1]])
    };
    let places: BTreeSet<[i64; 4]> = edges.iter().filter_map(on_grid).collect();
    let edge = |place: &[i64; 4]| {
        let [x0, y0, x1, y1] = place.map(|v| v as f64 * step);
        [[x0, y0], [x1, y1]]
    };
    let chain = Chain {
        edges: places.iter().map(edge).collect(),
        middle: middle(bounds),
        size: size(bounds),
    };
    known.insert((class, places)).then_some(chain)
}

/// The power of two below a size: things of one class are looked up together.
fn class(size: f64) -> i32 {
    size.max(1e-9).log2().floor() as i32
}

/// The outlines of each class from left to right, so that only those near a line are looked at.
struct Sorted<'a>(BTreeMap<i32, Vec<Inner<'a>>>);

impl<'a> Sorted<'a> {
    fn new(outlines: &[Inner<'a>]) -> Self {
        let mut sorted: BTreeMap<i32, Vec<Inner>> = BTreeMap::new();
        for outline in outlines {
            let class = class(size(outline.bounds));
            sorted.entry(class).or_default().push(*outline);
        }
        for outlines in sorted.values_mut() {
            outlines.sort_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]));
        }
        Self(sorted)
    }

    /// Those whose box a line comes near.
    fn near(&self, line: &Curve) -> impl Iterator<Item = &Inner<'a>> {
        let [x0, y0, x1, y1] = line.bounds;
        self.0.iter().flat_map(move |(class, outlines)| {
            let widest = 2_f64.powi(class + 1);
            let first = outlines.partition_point(|o| o.bounds[0] < x0 - widest);
            let near = outlines[first..]
                .iter()
                .take_while(move |o| o.bounds[0] <= x1);
            near.filter(move |o| {
                let [_, b, c, d] = o.bounds;
                c >= x0 && b <= y1 && d >= y0
            })
        })
    }

    /// What is left of a line without the stretches that lie in them. Each of them looks at the line
    /// as it was drawn: one line may run through thousands.
    fn cut(&self, line: &Curve, band: f64) -> Vec<Curve> {
        let inside = self
            .near(line)
            .flat_map(|o| inside_of(&line.points, o.ring, band));
        let left = without(&line.points, inside.collect()).into_iter();
        left.filter_map(Curve::new)
            .filter(|c| !c.is_dot())
            .collect()
    }
}

/// The chains by class and place.
struct Near<'a> {
    classes: BTreeSet<i32>,
    cells: HashMap<(i32, i64, i64), Vec<&'a Chain>>,
}

impl<'a> Near<'a> {
    /// No chain of this class counts beyond the next cell.
    fn cell(class: i32, p: P) -> (i64, i64) {
        let [x, y] = p.map(|v| (v / (REACH * 2_f64.powi(class + 1))).floor() as i64);
        (x, y)
    }

    fn new(chains: &'a [Chain]) -> Self {
        let mut near = Self {
            classes: BTreeSet::new(),
            cells: HashMap::new(),
        };
        for chain in chains {
            let class = class(chain.size);
            let (x, y) = Self::cell(class, chain.middle);
            near.classes.insert(class);
            near.cells.entry((class, x, y)).or_default().push(chain);
        }
        near
    }

    /// Whether they cover enough of the turn round an outline.
    fn go_round(&self, bounds: [f64; 4]) -> bool {
        let (turn, seen) = self.turn(bounds);
        let covered = turn.covered();
        covered > CORNER || covered > HALF && covered >= two_widest(middle(bounds), seen) + THIRD
    }

    /// What they cover of it, until it is more than a corner can, and the sides that do.
    fn turn(&self, bounds: [f64; 4]) -> (Turn, Vec<&Edge>) {
        let (middle, least) = (middle(bounds), SHORT * size(bounds));
        let mut turn = Turn::default();
        let mut seen: Vec<&Edge> = vec![];
        for &class in self.classes.iter().rev() {
            let (x, y) = Self::cell(class, middle);
            // Its own cell first, where most of them are.
            let steps = [0, -1, 1];
            let cells = steps
                .iter()
                .flat_map(|i| steps.map(|j| (class, x + i, y + j)));
            for chain in cells.filter_map(|c| self.cells.get(&c)).flatten() {
                if chain.size < least || far(chain.middle, middle) > REACH * chain.size {
                    continue;
                }
                for edge in &chain.edges {
                    turn.add(middle, edge);
                    seen.push(edge);
                }
                if turn.covered() > CORNER {
                    return (turn, seen);
                }
            }
        }
        (turn, seen)
    }
}

/// How much of the turn the two sides cover that cover most of it.
fn two_widest(from: P, mut edges: Vec<&Edge>) -> usize {
    let wide = |e: &&&Edge| span(from, e).map_or(0.0, |(_, by)| by.abs());
    let mut turn = Turn::default();
    for _ in 0..2 {
        let widest = (edges.iter()).max_by(|a, b| wide(a).total_cmp(&wide(b)));
        let Some(&side) = widest else {
            break;
        };
        // One side drawn in pieces is still one side.
        let is_on = |e: &&Edge| {
            e.iter()
                .all(|p| off(side, *p) <= 0.02 * far(side[0], side[1]))
        };
        let (on, others) = edges.into_iter().partition(is_on);
        let on: Vec<&Edge> = on;
        on.into_iter().for_each(|e| turn.add(from, e));
        edges = others;
    }
    turn.covered()
}

/// How far a point is from the straight line that an edge lies on.
fn off(edge: &Edge, p: P) -> f64 {
    left_of(edge[0], edge[1], p).abs() / far(edge[0], edge[1])
}

/// The directions in which something is seen.
#[derive(Default)]
struct Turn([u64; WORDS]);

impl Turn {
    fn covered(&self) -> usize {
        self.0.iter().map(|w| w.count_ones() as usize).sum()
    }

    fn add(&mut self, from: P, edge: &Edge) {
        let step = |angle: f64| (angle / std::f64::consts::TAU * TURN as f64 - 0.5).ceil() as i64;
        let Some((start, by)) = span(from, edge) else {
            return;
        };
        let (mut n, end) = (step(start.min(start + by)), step(start.max(start + by)));
        while n < end {
            let at = n.rem_euclid(TURN as i64) as usize;
            let count = (64 - at % 64).min((end - n) as usize);
            self.0[at / 64] |= (u64::MAX >> (64 - count)) << (at % 64);
            n += count as i64;
        }
    }
}

/// The direction from a point to the start of a line, and by how much it turns to its end. A line
/// through the point covers nothing.
fn span(from: P, [a, b]: &Edge) -> Option<(f64, f64)> {
    use std::f64::consts::{PI, TAU};
    let to = |p: &P| (p[1] - from[1]).atan2(p[0] - from[0]);
    let start = to(a);
    let by = (to(b) - start + PI).rem_euclid(TAU) - PI;
    (by.abs() < PI - 1e-9 && far(from, *a) > 0.0 && far(from, *b) > 0.0).then_some((start, by))
}

/// The corners of an outline that stick out: of a round one, eight of its points.
fn corners(ring: &[P]) -> Vec<P> {
    let mut found: Vec<P> = vec![];
    for (x, y) in [
        (1, 0),
        (2, 1),
        (1, 1),
        (1, 2),
        (0, 1),
        (-1, 2),
        (-1, 1),
        (-2, 1),
    ] {
        for sign in [1.0, -1.0] {
            let out = |p: &P| sign * (p[0] * f64::from(x) + p[1] * f64::from(y));
            let most = ring.iter().max_by(|a, b| out(a).total_cmp(&out(b)));
            found.extend(most.filter(|p| !found.contains(p)));
        }
    }
    found
}

/// What a rubber band round the points would touch, counter-clockwise.
pub fn hull(mut points: Vec<P>) -> Vec<P> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut ring: Vec<P> = vec![];
    for backwards in [false, true] {
        let kept = ring.len();
        for n in 0..points.len() {
            let p = points[if backwards { points.len() - 1 - n } else { n }];
            while ring.len() >= kept + 2
                && left_of(ring[ring.len() - 2], ring[ring.len() - 1], p) <= 0.0
            {
                ring.pop();
            }
            ring.push(p);
        }
        ring.pop();
    }
    ring
}

fn left_of(a: P, b: P, p: P) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// Whether a point is this far inside.
fn is_in(hull: &[P], p: P, by: f64) -> bool {
    let next = hull.iter().cycle().skip(1);
    let far_in = |(a, b): (&P, &P)| left_of(*a, *b, p) > by * far(*a, *b);
    hull.len() > 2 && hull.iter().zip(next).all(far_in)
}
