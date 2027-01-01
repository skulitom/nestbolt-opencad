//! Small drawings, and a reader of a layout that shares nothing with the crate but `transform`.
#![allow(dead_code)]
pub mod follow;

use nest::*;

pub type P = [f64; 2];

pub fn object(handle: &str, layer: &str, geometry: Geometry) -> Object {
    Object {
        handle: handle.into(),
        layer: layer.into(),
        selected: true,
        geometry,
        extent: None,
    }
}

pub fn unselected(mut object: Object) -> Object {
    object.selected = false;
    object
}

pub fn line(handle: &str, layer: &str, start: P, end: P) -> Object {
    object(handle, layer, Geometry::Line { start, end })
}

pub fn arc(handle: &str, layer: &str, center: P, radius: f64, from: f64, to: f64) -> Object {
    let geometry = Geometry::Arc {
        center,
        radius,
        start_deg: from,
        end_deg: to,
    };
    object(handle, layer, geometry)
}

pub fn circle(handle: &str, layer: &str, center: P, radius: f64) -> Object {
    object(handle, layer, Geometry::Circle { center, radius })
}

pub fn polyline(handle: &str, layer: &str, points: &[P], closed: bool) -> Object {
    let vertices = points.iter().map(|p| [p[0], p[1], 0.0, 0.0, 0.0]).collect();
    object(handle, layer, Geometry::Polyline { vertices, closed })
}

pub fn rect(handle: &str, layer: &str, at: P, w: f64, h: f64) -> Object {
    let [x, y] = at;
    let points = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    polyline(handle, layer, &points, true)
}

pub fn text(handle: &str, layer: &str, at: P) -> Object {
    let geometry = Geometry::Text {
        at,
        to: None,
        height: 3.0,
        rotation_deg: 0.0,
        value: format!("text {handle}"),
    };
    object(handle, layer, geometry)
}

pub fn unsupported(what: &str, bounds: Option<[f64; 4]>, blocks_nest: bool) -> Geometry {
    Geometry::Unsupported {
        what: what.into(),
        bounds,
        blocks_nest,
    }
}

/// 300 x 200, gap 2, margin 5, quarter turns, one copy, one second, millimetres.
pub fn settings(roles: &[(&str, Role)]) -> Settings {
    Settings {
        sheet: [300.0, 200.0],
        gap: 2.0,
        margin: 5.0,
        turning: Turning::Quarter,
        copies: 1,
        seconds: 1.0,
        unit_mm: 1.0,
        roles: roles.iter().map(|(l, r)| (l.to_string(), *r)).collect(),
    }
}

pub fn run(objects: &[Object], settings: &Settings) -> (Prepared, Layout) {
    let prepared = prepare(objects, settings).unwrap_or_else(|n| panic!("prepare: {n:#?}"));
    let layout = search(&prepared, &mut |_, _| {}).unwrap_or_else(|n| panic!("search: {n:#?}"));
    read(objects, settings, &layout);
    accounted(objects, &prepared, &layout);
    (prepared, layout)
}

/// Every selected object goes along with one part, or it is named.
fn accounted(objects: &[Object], prepared: &Prepared, layout: &Layout) {
    let first = layout.copies.iter().filter(|c| c.number == 1);
    let named = prepared.notes.iter().flat_map(|n| &n.handles);
    let mut seen: Vec<&String> = first.flat_map(|c| &c.members).chain(named).collect();
    seen.sort();
    let count = seen.len();
    seen.dedup();
    assert_eq!(seen.len(), count, "an object in two places");
    for o in objects.iter().filter(|o| o.selected) {
        let gone = seen.binary_search(&&o.handle).is_err();
        assert!(!gone || !layout.unplaced.is_empty(), "{} is gone", o.handle);
    }
}

pub fn members(layout: &Layout, part: usize) -> Vec<&str> {
    let copy = layout.copies.iter().find(|c| c.part == part).unwrap();
    copy.members.iter().map(String::as_str).collect()
}

/// The number that each unplaced notice begins with.
pub fn missing(layout: &Layout) -> usize {
    let number = |n: &Notice| -> usize { n.text.split(' ').next().unwrap().parse().unwrap() };
    layout.unplaced.iter().map(number).sum()
}

/// Points along a shape, always the same number for the same kind.
pub fn sample(g: &Geometry) -> Vec<P> {
    let n = 240;
    let on = |c: P, r: f64, deg: f64| {
        let (s, k) = deg.to_radians().sin_cos();
        [c[0] + r * k, c[1] + r * s]
    };
    let sweep = |a: f64, b: f64| match (b - a).rem_euclid(360.0) {
        s if s < 1e-9 => 360.0,
        s => s,
    };
    match g {
        Geometry::Line { start, end } => vec![*start, *end],
        Geometry::Circle { center, radius } => (0..=n)
            .map(|i| on(*center, *radius, 360.0 * i as f64 / n as f64))
            .collect(),
        Geometry::Arc {
            center,
            radius,
            start_deg,
            end_deg,
        } => (0..=n)
            .map(|i| {
                let t = sweep(*start_deg, *end_deg) * i as f64 / n as f64;
                on(*center, *radius, start_deg + t)
            })
            .collect(),
        Geometry::Ellipse {
            center,
            major,
            ratio,
            start_deg,
            end_deg,
        } => (0..=n)
            .map(|i| {
                let t = start_deg + sweep(*start_deg, *end_deg) * i as f64 / n as f64;
                let (s, k) = t.to_radians().sin_cos();
                let minor = [-major[1] * ratio, major[0] * ratio];
                [
                    center[0] + major[0] * k + minor[0] * s,
                    center[1] + major[1] * k + minor[1] * s,
                ]
            })
            .collect(),
        Geometry::Polyline { vertices, closed } => {
            let mut out = vec![];
            let count = vertices.len() - usize::from(!closed);
            for i in 0..count {
                let (a, b) = (vertices[i], vertices[(i + 1) % vertices.len()]);
                let steps = if a[2] == 0.0 { 1 } else { n };
                for k in 0..=steps {
                    out.push(bulge_point(a, b, k as f64 / steps as f64));
                }
            }
            out
        }
        Geometry::Spline {
            degree,
            control_points,
            knots,
            weights,
            ..
        } => {
            let d = *degree as usize;
            let (lo, hi) = (knots[d], knots[knots.len() - d - 1]);
            (0..=n)
                .map(|i| {
                    let u = lo + (hi - lo) * i as f64 / n as f64;
                    basis_point(d, knots, control_points, weights, u.min(hi - 1e-12))
                })
                .collect()
        }
        Geometry::Text {
            at,
            to,
            rotation_deg,
            ..
        } => [*at, on(*at, 10.0, *rotation_deg)]
            .into_iter()
            .chain(*to)
            .collect(),
        Geometry::Unsupported { .. } => vec![],
    }
}

/// The point at `t` of the arc whose bulge is a quarter of its angle's tangent.
fn bulge_point(a: [f64; 5], b: [f64; 5], t: f64) -> P {
    let half = 2.0 * a[2].atan();
    let chord = [b[0] - a[0], b[1] - a[1]];
    if half.abs() < 1e-9 {
        return [a[0] + chord[0] * t, a[1] + chord[1] * t];
    }
    // From `a`, a chord to the point at `t` is turned by half the angle still to go.
    let length = (half * t).sin() / half.sin();
    let (s, c) = (-half * (1.0 - t)).sin_cos();
    [
        a[0] + length * (c * chord[0] - s * chord[1]),
        a[1] + length * (s * chord[0] + c * chord[1]),
    ]
}

/// Cox and de Boor's sum, straight from the textbook.
fn basis_point(degree: usize, knots: &[f64], points: &[P], weights: &[f64], u: f64) -> P {
    fn basis(i: usize, d: usize, u: f64, k: &[f64]) -> f64 {
        if d == 0 {
            return f64::from(u8::from(k[i] <= u && u < k[i + 1]));
        }
        let part = |top: f64, bottom: f64| if bottom == 0.0 { 0.0 } else { top / bottom };
        part(u - k[i], k[i + d] - k[i]) * basis(i, d - 1, u, k)
            + part(k[i + d + 1] - u, k[i + d + 1] - k[i + 1]) * basis(i + 1, d - 1, u, k)
    }
    let (mut x, mut y, mut w) = (0.0, 0.0, 0.0);
    for (i, p) in points.iter().enumerate() {
        let b = basis(i, degree, u, knots) * weights.get(i).copied().unwrap_or(1.0);
        (x, y, w) = (x + b * p[0], y + b * p[1], w + b);
    }
    [x / w, y / w]
}

pub fn turned(p: P, deg: f64, shift: P) -> P {
    let (s, c) = deg.to_radians().sin_cos();
    [
        c * p[0] - s * p[1] + shift[0],
        s * p[0] + c * p[1] + shift[1],
    ]
}

/// The middle of a circle.
fn centre(circle: &[P]) -> Vec<P> {
    let (right, left) = (circle[0], circle[circle.len() / 2]);
    vec![[(right[0] + left[0]) / 2.0, (right[1] + left[1]) / 2.0]]
}

pub fn away(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn to_segment(p: P, a: P, b: P) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let square = d[0] * d[0] + d[1] * d[1];
    let t = if square == 0.0 {
        0.0
    } else {
        ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / square
    };
    let t = t.clamp(0.0, 1.0);
    away(p, [a[0] + t * d[0], a[1] + t * d[1]])
}

/// What a workshop would find with a ruler: every copy whole, turned as it says, on its sheet
/// inside the margin, and no closer to its neighbours than the gap.
pub fn read(objects: &[Object], settings: &Settings, layout: &Layout) {
    assert_eq!(layout.asked, layout.copies.len() + missing(layout));
    // Chords instead of arcs come this much closer.
    let near = 0.01 / settings.unit_mm;
    let mut cuts: Vec<(usize, Vec<Vec<P>>)> = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for copy in &layout.copies {
        assert!(seen.insert((copy.part, copy.number)), "a copy twice");
        assert!((1..=settings.copies).contains(&copy.number));
        assert!(copy.sheet < layout.sheets);
        let mut curves = vec![];
        for handle in &copy.members {
            let original = objects.iter().find(|o| &o.handle == handle).unwrap();
            let written = transform(&original.geometry, copy.turn_deg, copy.shift).unwrap();
            let (from, to) = (sample(&original.geometry), sample(&written));
            assert_eq!(from.len(), to.len());
            // A circle has no first point.
            let round = matches!(written, Geometry::Circle { .. });
            let middle = |s: Vec<P>| if round { centre(&s) } else { s };
            for (p, q) in middle(from).iter().zip(&middle(to.clone())) {
                assert!(away(turned(*p, copy.turn_deg, copy.shift), *q) < 1e-6);
            }
            let cut = settings.roles.get(&original.layer) == Some(&Role::Cut);
            if cut && !matches!(original.geometry, Geometry::Text { .. }) {
                let left = copy.sheet as f64 * layout.sheet_step;
                for q in &to {
                    let (x, y) = (q[0] - left, q[1]);
                    let edge = x
                        .min(y)
                        .min(settings.sheet[0] - x)
                        .min(settings.sheet[1] - y);
                    assert!(
                        edge > settings.margin - near,
                        "{edge} from the sheet's edge"
                    );
                }
                curves.push(to);
            }
        }
        cuts.push((copy.sheet, curves));
    }
    for (i, (sheet, a)) in cuts.iter().enumerate() {
        for (other, b) in &cuts[..i] {
            if sheet != other {
                continue;
            }
            for (p, line) in a
                .iter()
                .flatten()
                .flat_map(|p| b.iter().map(move |l| (p, l)))
            {
                for s in line.windows(2) {
                    let gap = to_segment(*p, s[0], s[1]);
                    assert!(gap > settings.gap - near, "{gap} between two copies");
                }
            }
        }
    }
    for sheet in 0..layout.sheets {
        assert!(
            layout.copies.iter().any(|c| c.sheet == sheet),
            "empty sheet"
        );
    }
    assert!(layout.sheets < 2 || layout.sheet_step > settings.sheet[0]);
}

/// A drawing as workshops have them: a frame with its title, six parts, bend lines and numbers.
pub fn job() -> Vec<Object> {
    let bulge = (std::f64::consts::PI / 8.0).tan();
    let corner = |x: f64, y: f64, b: f64| [x, y, b, 0.0, 0.0];
    let rounded = Geometry::Polyline {
        vertices: vec![
            corner(0.0, 0.0, 0.0),
            corner(180.0, 0.0, bulge),
            corner(200.0, 20.0, 0.0),
            corner(200.0, 100.0, 0.0),
            corner(0.0, 100.0, 0.0),
        ],
        closed: true,
    };
    vec![
        rect("F", "FRAME", [-100.0, -100.0], 1400.0, 700.0),
        text("F1", "FRAME", [-90.0, -60.0]),
        rect("F2", "FRAME", [990.0, -90.0], 300.0, 80.0),
        text("F3", "FRAME", [1010.0, -60.0]),
        object("A", "OUTLINE", rounded),
        circle("A1", "HOLES", [20.0, 20.0], 6.0),
        circle("A2", "HOLES", [150.0, 50.0], 25.0),
        text("A3", "NUMBERS", [60.0, 50.0]),
        rect("B", "OUTLINE", [300.0, 0.0], 150.0, 100.0),
        circle("B1", "HOLES", [330.0, 20.0], 6.0),
        rect("B2", "HOLES", [400.0, 60.0], 30.0, 20.0),
        line("B3", "BEND", [370.0, 0.0], [370.0, 100.0]),
        line("B4", "BEND", [300.0, 50.0], [370.0, 50.0]),
        circle("C", "OUTLINE", [600.0, 60.0], 60.0),
        circle("C1", "HOLES", [600.0, 60.0], 15.0),
        circle("C2", "HOLES", [650.0, 60.0], 4.0),
        circle("C3", "BEND", [600.0, 60.0], 40.0),
        circle("D", "OUTLINE", [30.0, 300.0], 30.0),
        text("D1", "NUMBERS", [30.0, 300.0]),
        rect("E", "OUTLINE", [300.0, 300.0], 120.0, 80.0),
        circle("E1", "HOLES", [340.0, 340.0], 12.0),
        line("G", "OUTLINE", [600.0, 300.0], [700.0, 300.0]),
        line("G1", "OUTLINE", [700.0, 300.0], [700.0, 340.0]),
        line("G2", "OUTLINE", [640.0, 340.0], [700.0, 340.0]),
        line("G3", "OUTLINE", [640.0, 340.0], [640.0, 400.0]),
        line("G4", "OUTLINE", [600.0, 400.0], [640.0, 400.0]),
        line("G5", "OUTLINE", [600.0, 400.0], [600.0, 300.0]),
        circle("G6", "HOLES", [620.0, 320.0], 8.0),
        text("G7", "NUMBERS", [650.0, 320.0]),
    ]
}

pub const JOB_PARTS: [&str; 6] = [
    "A A1 A2 A3",
    "B B1 B2 B3 B4",
    "C C1 C2 C3",
    "D D1",
    "E E1",
    "G G1 G2 G3 G4 G5 G6 G7",
];

pub fn job_roles(frame: Role) -> Settings {
    let mut s = settings(&[
        ("OUTLINE", Role::Cut),
        ("HOLES", Role::Cut),
        ("BEND", Role::Mark),
        ("NUMBERS", Role::Mark),
        ("FRAME", frame),
    ]);
    s.sheet = [1500.0, 1000.0];
    s
}

/// The members of each part, as one line of handles.
pub fn parts_of(objects: &[Object], settings: &Settings) -> Result<Vec<String>, Vec<Notice>> {
    let prepared = prepare(objects, settings)?;
    let line = |part| prepared.members(part).collect::<Vec<_>>().join(" ");
    Ok((0..prepared.parts).map(line).collect())
}

pub fn named<'a>(objects: &'a mut [Object], handle: &str) -> &'a mut Object {
    objects.iter_mut().find(|o| o.handle == handle).unwrap()
}
