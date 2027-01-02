//! What one shape is: its points, its turning, and how it lies to an outline.
use nestbolt_core::curves::{Segment, contains};

use crate::Geometry;

pub type P = [f64; 2];

/// The most points in one line. The engine takes 10,000 for a whole part.
const MOST: usize = 20_000;

/// Ends this close, in mm, are one point: the importer's own measure.
pub const JOIN: f64 = nestbolt_core::import::SILENT_JOIN_MM;

pub fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A point in the middle of the shapes, in whole units. Everything is computed from there: on a map
/// the coordinates of a plate are a thousand million times its size, and its area drowns in them.
pub fn middle_of<'a>(shapes: impl Iterator<Item = &'a Geometry>) -> P {
    let firsts: Vec<P> = shapes
        .filter_map(|g| landmarks(g).0.first().copied())
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .collect();
    [0, 1].map(|axis| {
        let mut values: Vec<f64> = firsts.iter().map(|p| p[axis]).collect();
        values.sort_by(f64::total_cmp);
        values.get(values.len() / 2).map_or(0.0, |v| v.floor())
    })
}

/// The shape as seen from `origin`.
pub fn moved_by(shape: &Geometry, origin: P) -> Option<Geometry> {
    transform(shape, 0.0, origin.map(|v| -v))
}

/// The area that a ring encloses, taken from one of its own points.
pub fn area(ring: &[P]) -> f64 {
    let Some(&[x, y]) = ring.first() else {
        return 0.0;
    };
    let near: Vec<P> = ring.iter().map(|p| [p[0] - x, p[1] - y]).collect();
    nestbolt_core::curves::signed_area(&near).abs()
}

/// A turn about the origin, exact at the quarters, and then a shift.
#[derive(Clone, Copy)]
pub struct Move {
    sin: f64,
    cos: f64,
    shift: P,
}

impl Move {
    pub fn new(turn_deg: f64, shift: P) -> Self {
        let turn = turn_deg.rem_euclid(360.0);
        let (sin, cos) = match turn {
            0.0 | 360.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            180.0 => (0.0, -1.0),
            270.0 => (-1.0, 0.0),
            _ => turn.to_radians().sin_cos(),
        };
        Self { sin, cos, shift }
    }

    pub fn vector(&self, p: P) -> P {
        [
            self.cos * p[0] - self.sin * p[1],
            self.sin * p[0] + self.cos * p[1],
        ]
    }

    pub fn point(&self, p: P) -> P {
        let [x, y] = self.vector(p);
        [x + self.shift[0], y + self.shift[1]]
    }
}

/// Counter-clockwise from `start` to `end`; equal angles are a whole turn.
pub fn sweep(start_deg: f64, end_deg: f64) -> f64 {
    let sweep = (end_deg - start_deg).rem_euclid(360.0);
    if sweep < 1e-9 || sweep > 360.0 - 1e-9 {
        360.0
    } else {
        sweep
    }
}

pub fn transform(shape: &Geometry, turn_deg: f64, shift: P) -> Option<Geometry> {
    if ![turn_deg, shift[0], shift[1]].iter().all(|v| v.is_finite()) {
        return None;
    }
    let m = Move::new(turn_deg, shift);
    let mut out = shape.clone();
    match &mut out {
        Geometry::Line { start, end } => (*start, *end) = (m.point(*start), m.point(*end)),
        Geometry::Arc {
            center,
            start_deg,
            end_deg,
            ..
        } => {
            let whole = sweep(*start_deg, *end_deg) == 360.0;
            *center = m.point(*center);
            *start_deg = (*start_deg + turn_deg).rem_euclid(360.0);
            *end_deg = if whole {
                *start_deg + 360.0
            } else {
                (*end_deg + turn_deg).rem_euclid(360.0)
            };
        }
        Geometry::Circle { center, .. } => *center = m.point(*center),
        // Its angles count from the major axis, which turns with it.
        Geometry::Ellipse { center, major, .. } => {
            (*center, *major) = (m.point(*center), m.vector(*major));
        }
        Geometry::Polyline { vertices, .. } => {
            for v in vertices {
                [v[0], v[1]] = m.point([v[0], v[1]]);
            }
        }
        Geometry::Spline { control_points, .. } => {
            for p in control_points {
                *p = m.point(*p);
            }
        }
        Geometry::Text {
            at,
            to,
            rotation_deg,
            ..
        } => {
            (*at, *to) = (m.point(*at), to.map(|p| m.point(p)));
            *rotation_deg = (*rotation_deg + turn_deg).rem_euclid(360.0);
        }
        Geometry::Unsupported { .. } => return None,
    }
    Some(out)
}

pub fn kind(shape: &Geometry) -> &str {
    match shape {
        Geometry::Line { .. } => "line",
        Geometry::Arc { .. } => "arc",
        Geometry::Circle { .. } => "circle",
        Geometry::Ellipse { .. } => "ellipse",
        Geometry::Polyline { .. } => "polyline",
        Geometry::Spline { .. } => "spline",
        Geometry::Text { .. } => "text",
        Geometry::Unsupported { what, .. } => what,
    }
}

/// The arc of a polyline's bulge.
pub fn bulge(a: P, b: P, bulge: f64) -> Segment {
    let chord = [b[0] - a[0], b[1] - a[1]];
    if bulge.abs() < 1e-12 || (chord[0] == 0.0 && chord[1] == 0.0) {
        return Segment::Line { to: b };
    }
    // From the middle of the chord to the centre, in chords.
    let k = (1.0 - bulge * bulge) / (4.0 * bulge);
    let center = [
        (a[0] + b[0]) / 2.0 - k * chord[1],
        (a[1] + b[1]) / 2.0 + k * chord[0],
    ];
    let radius = far(center, a);
    Segment::Arc {
        center,
        radii: [radius, radius],
        rotation: 0.0,
        start: (a[1] - center[1]).atan2(a[0] - center[0]),
        sweep: 4.0 * bulge.atan(),
    }
}

/// A shape as points in mm, no further than `tolerance` from it; a text is its anchor.
pub struct Curve {
    pub points: Vec<P>,
    pub closed: bool,
    pub length: f64,
    pub bounds: [f64; 4],
}

impl Curve {
    pub fn ends(&self) -> [P; 2] {
        [self.points[0], self.points[self.points.len() - 1]]
    }

    pub fn new(points: Vec<P>) -> Option<Self> {
        // Further out than 10,000 km the numbers are too coarse for a cut.
        let near = points.iter().flatten().all(|v| v.abs() <= 1e10);
        if points.is_empty() || points.len() > MOST || !near {
            return None;
        }
        let bounds = nestbolt_core::curves::bounds(&points);
        let mut curve = Self {
            length: points.windows(2).map(|w| far(w[0], w[1])).sum(),
            closed: false,
            bounds,
            points,
        };
        let [a, b] = curve.ends();
        curve.closed = far(a, b) <= JOIN && !curve.is_dot();
        Some(curve)
    }

    pub fn is_dot(&self) -> bool {
        let [x0, y0, x1, y1] = self.bounds;
        far([x0, y0], [x1, y1]) <= JOIN
    }
}

/// `None`: its numbers make no shape.
pub fn curve(shape: &Geometry, unit: f64, tolerance: f64) -> Option<Curve> {
    let mm = |p: &P| [p[0] * unit, p[1] * unit];
    let round = |center: &P, major: P, ratio: f64, start_deg: f64, end_deg: f64| {
        let radius = major[0].hypot(major[1]) * unit;
        if !(radius > 0.0 && ratio > 0.0 && (radius * ratio).is_finite()) {
            return None;
        }
        let (start, sweep) = (start_deg.to_radians(), sweep(start_deg, end_deg));
        let arc = |sweep: f64| Segment::Arc {
            center: mm(center),
            radii: [radius, radius * ratio],
            rotation: major[1].atan2(major[0]),
            start,
            sweep,
        };
        let mut points = vec![arc(0.0).end()];
        let arc = arc(sweep.to_radians());
        arc.flatten(points[0], tolerance, &mut points).ok()?;
        Some(points)
    };
    let points = match shape {
        Geometry::Line { start, end } => vec![mm(start), mm(end)],
        Geometry::Arc {
            center,
            radius,
            start_deg,
            end_deg,
        } if *radius > 0.0 => round(center, [*radius, 0.0], 1.0, *start_deg, *end_deg)?,
        Geometry::Circle { center, radius } if *radius > 0.0 => {
            round(center, [*radius, 0.0], 1.0, 0.0, 360.0)?
        }
        Geometry::Ellipse {
            center,
            major,
            ratio,
            start_deg,
            end_deg,
        } => round(center, *major, *ratio, *start_deg, *end_deg)?,
        Geometry::Polyline { vertices, closed } if vertices.len() > 1 => {
            let mut points = vec![mm(&[vertices[0][0], vertices[0][1]])];
            let next = vertices.iter().cycle().skip(1);
            let edges = vertices.len() - usize::from(!closed);
            for (a, b) in vertices.iter().zip(next).take(edges) {
                let (a, b) = (mm(&[a[0], a[1]]), (mm(&[b[0], b[1]]), a[2]));
                bulge(a, b.0, b.1).flatten(a, tolerance, &mut points).ok()?;
            }
            points
        }
        Geometry::Spline {
            degree,
            control_points,
            knots,
            weights,
            ..
        } => {
            let points: Vec<P> = control_points.iter().map(mm).collect();
            spline(*degree as usize, &points, knots, weights, tolerance)?
        }
        Geometry::Text { at, .. } => vec![mm(at)],
        _ => return None,
    };
    Curve::new(points)
}

fn spline(d: usize, points: &[P], knots: &[f64], weights: &[f64], within: f64) -> Option<Vec<P>> {
    let n = points.len();
    let sound = d >= 1
        && n > d
        && knots.len() == n + d + 1
        && knots.iter().all(|k| k.is_finite())
        && knots.is_sorted()
        && (weights.is_empty() || weights.len() == n)
        && weights.iter().all(|w| w.is_finite() && *w > 0.0);
    if !sound {
        return None;
    }
    let weight = |i: usize| weights.get(i).copied().unwrap_or(1.0);
    // De Boor's algorithm on weighted points, inside the span that begins at knot `k`.
    let at = |k: usize, u: f64| {
        let mut p: Vec<[f64; 3]> = (k - d..=k)
            .map(|i| {
                [
                    points[i][0] * weight(i),
                    points[i][1] * weight(i),
                    weight(i),
                ]
            })
            .collect();
        for r in 1..=d {
            for j in (r..=d).rev() {
                let i = j + k - d;
                let t = (u - knots[i]) / (knots[i + d + 1 - r] - knots[i]);
                p[j] = std::array::from_fn(|c| (1.0 - t) * p[j - 1][c] + t * p[j][c]);
            }
        }
        [p[d][0] / p[d][2], p[d][1] / p[d][2]]
    };
    let mut out = vec![];
    for k in (d..n).filter(|&k| knots[k] < knots[k + 1]) {
        let mut steps = 8;
        let span = loop {
            let on = |i: usize| {
                let t = i as f64 / (2 * steps) as f64;
                at(k, knots[k] + (knots[k + 1] - knots[k]) * t)
            };
            let fine: Vec<P> = (0..=2 * steps).map(on).collect();
            let off = |w: &[P]| to_segment(w[1], w[0], w[2]);
            let worst = fine.windows(3).step_by(2).map(off).fold(0.0, f64::max);
            if worst <= within || steps >= 2048 {
                break fine;
            }
            steps *= 2;
        };
        out.extend(&span[usize::from(!out.is_empty())..]);
    }
    Some(out)
}

pub fn to_segment(p: P, a: P, b: P) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let square = d[0] * d[0] + d[1] * d[1];
    if square == 0.0 {
        return far(p, a);
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / square).clamp(0.0, 1.0);
    far(p, [a[0] + t * d[0], a[1] + t * d[1]])
}

fn edges(ring: &[P]) -> impl Iterator<Item = (P, P)> {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
}

/// Two shapes drawn on top of each other, whichever way round and in whatever pieces.
pub fn same(a: &Curve, b: &Curve) -> bool {
    const NEAR: f64 = 3.0 * JOIN;
    let near = |x: f64, y: f64, within: f64| (x - y).abs() <= within;
    if a.closed != b.closed
        || !near(a.length, b.length, 4.0 * NEAR)
        || !std::iter::zip(a.bounds, b.bounds).all(|(x, y)| near(x, y, NEAR))
    {
        return false;
    }
    // Neighbours in a chain of tiny pieces are this near without being the same.
    if a.length < 8.0 * NEAR {
        let back = a.points.iter().rev();
        return a.points == b.points || back.eq(b.points.iter());
    }
    let on = |a: &Curve, b: &Curve| {
        a.points.iter().all(|p| {
            let mut pieces = b.points.windows(2);
            pieces.any(|w| to_segment(*p, w[0], w[1]) <= NEAR)
        })
    };
    on(a, b) && on(b, a)
}

/// Where the points of a path lie to an outline.
#[derive(Clone, Copy, Default)]
pub struct Lies {
    pub inside: bool,
    pub on: bool,
    pub outside: bool,
}

/// `band`: this near to the outline is on it.
pub fn lies(path: &[P], ring: &[P], band: f64) -> Lies {
    let mut found = Lies::default();
    let mut see = |p: P| {
        if edges(ring).any(|(a, b)| to_segment(p, a, b) <= band) {
            found.on = true;
        } else if contains(ring, p) {
            found.inside = true;
        } else {
            found.outside = true;
        }
        found.inside && found.outside
    };
    if path.iter().any(|p| see(*p)) {
        return found;
    }
    // Between two of its points a line may leave the outline and come back.
    for w in path.windows(2) {
        let halfway = |t: &[f64]| (t[0] + t[1]) / 2.0;
        let cuts = cuts(w[0], w[1], ring);
        let mut between = cuts.windows(2).map(halfway);
        if between.any(|t| see(on_the_way(w, t))) {
            return found;
        }
    }
    found
}

/// Where a line cuts a ring, as shares of its length, with its two ends.
fn cuts(a: P, b: P, ring: &[P]) -> Vec<f64> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let side = |p: P| d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0]);
    let mut cuts = vec![0.0, 1.0];
    for (c, e) in edges(ring) {
        let (s, t) = (side(c), side(e));
        if (s > 0.0) != (t > 0.0) {
            let k = s / (s - t);
            let x = [c[0] + k * (e[0] - c[0]), c[1] + k * (e[1] - c[1])];
            let along = (x[0] - a[0]) * d[0] + (x[1] - a[1]) * d[1];
            cuts.push(along / (d[0] * d[0] + d[1] * d[1]));
        }
    }
    cuts.retain(|t| (0.0..=1.0).contains(t));
    cuts.sort_by(f64::total_cmp);
    cuts
}

fn on_the_way(line: &[P], t: f64) -> P {
    [0, 1].map(|n| line[0][n] + t * (line[1][n] - line[0][n]))
}

/// The stretches of a path that lie inside a ring: 2.5 is half way from its third point to the next.
pub fn inside_of(path: &[P], ring: &[P], band: f64) -> Vec<[f64; 2]> {
    let mut inside = vec![];
    for (n, w) in path.windows(2).enumerate() {
        for c in cuts(w[0], w[1], ring).windows(2) {
            if lies(&[on_the_way(w, (c[0] + c[1]) / 2.0)], ring, band).inside {
                inside.push([n as f64 + c[0], n as f64 + c[1]]);
            }
        }
    }
    inside
}

/// What is left of a path without these stretches.
pub fn without(path: &[P], mut stretches: Vec<[f64; 2]>) -> Vec<Vec<P>> {
    let end = (path.len() - 1) as f64;
    stretches.push([end, end]);
    stretches.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let at = |t: f64| {
        let n = (t as usize).min(path.len() - 2);
        on_the_way(&path[n..], t - n as f64)
    };
    let (mut left, mut from) = (vec![], 0.0);
    for [start, stop] in stretches {
        if start > from {
            let between = from as usize + 1..start.ceil() as usize;
            let mut piece = vec![at(from)];
            piece.extend_from_slice(&path[between]);
            piece.push(at(start));
            left.push(piece);
        }
        from = f64::max(from, stop);
    }
    left
}

/// The points and the numbers that fix a shape: moved as a whole, the first move with it and
/// the second stay as they are.
pub fn landmarks(shape: &Geometry) -> (Vec<P>, Vec<f64>) {
    let round = |c: P, major: P, ratio: f64, start: f64, end: f64| {
        let sweep = sweep(start, end);
        [0.0, 0.3, 0.6, 1.0].map(|t| {
            let (s, k) = (start + t * sweep).to_radians().sin_cos();
            [
                c[0] + k * major[0] - s * ratio * major[1],
                c[1] + k * major[1] + s * ratio * major[0],
            ]
        })
    };
    match shape {
        Geometry::Line { start, end } => (vec![*start, *end], vec![]),
        Geometry::Arc {
            center,
            radius,
            start_deg,
            end_deg,
        } => {
            let on = round(*center, [*radius, 0.0], 1.0, *start_deg, *end_deg);
            (on.to_vec(), vec![*radius])
        }
        Geometry::Circle { center, radius } => (vec![*center], vec![*radius]),
        Geometry::Ellipse {
            center,
            major,
            ratio,
            start_deg,
            end_deg,
        } => {
            let on = round(*center, *major, *ratio, *start_deg, *end_deg);
            (on.to_vec(), vec![*ratio])
        }
        Geometry::Polyline { vertices, closed } => {
            let rest = vertices.iter().flat_map(|v| v[2..].to_vec());
            let points = vertices.iter().map(|v| [v[0], v[1]]);
            let closed = f64::from(u8::from(*closed));
            (points.collect(), rest.chain([closed]).collect())
        }
        Geometry::Spline {
            degree,
            control_points,
            knots,
            weights,
            closed,
        } => {
            let rest = knots.iter().chain(weights).copied();
            let more = [f64::from(*degree), f64::from(u8::from(*closed))];
            (control_points.clone(), rest.chain(more).collect())
        }
        Geometry::Text {
            at,
            to,
            height,
            rotation_deg,
            ..
        } => {
            let (s, c) = rotation_deg.to_radians().sin_cos();
            let reads_to = [at[0] + height * c, at[1] + height * s];
            let points = [*at, reads_to].into_iter().chain(*to);
            (points.collect(), vec![*height])
        }
        Geometry::Unsupported { .. } => (vec![], vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two outlines lie over a path, one of them over the other. Its corners stay where they are.
    #[test]
    fn a_path_is_left_without_what_lies_in_outlines() {
        let path = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [20.0, 10.0]];
        let over = |a: f64, b: f64| [[a, -1.0], [b, -1.0], [b, 1.0], [a, 1.0]];
        let rings = [over(2.0, 8.0), over(3.0, 5.0)];
        let inside = rings.iter().flat_map(|r| inside_of(&path, r, 1e-3));
        let left = without(&path, inside.collect());
        let corners = vec![[8.0, 0.0], [10.0, 0.0], [10.0, 10.0], [20.0, 10.0]];
        assert_eq!(left, [vec![[0.0, 0.0], [2.0, 0.0]], corners]);
        assert_eq!(without(&path, vec![]), [path.to_vec()]);
        assert!(without(&path, vec![[0.0, 3.0]]).is_empty());
    }
}
