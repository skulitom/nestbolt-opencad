//! Random orders: every copy whole and counted, and no broken one gets past the check.
mod common;
use common::*;
use nest::*;

/// SplitMix64.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn within(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

struct Order {
    objects: Vec<Object>,
    /// The handles of each part, sorted.
    parts: Vec<Vec<String>>,
    settings: Settings,
}

fn order(seed: u64) -> Order {
    let r = &mut Random(seed);
    let inches = r.below(3) == 0;
    let unit = if inches { 25.4 } else { 1.0 };
    let mut settings = settings(&[("CUT", Role::Cut), ("MARK", Role::Mark)]);
    settings.turning = [Turning::Any, Turning::Quarter, Turning::None][r.below(3) as usize];
    settings.copies = 1 + r.below(4) as u32;
    settings.gap = r.within(0.0, 4.0);
    settings.margin = r.within(0.0, 8.0);
    settings.seconds = 0.8;
    let (mut objects, mut parts) = (vec![], vec![]);
    let (mut x, y) = (r.within(-9000.0, 9000.0), r.within(-9000.0, 9000.0));
    let mut number = 0;
    for _ in 0..2 + r.below(4) {
        let mut own = vec![];
        let mut add = |mut o: Object| {
            number += 1;
            o.handle = format!("{number:X}");
            own.push(o);
        };
        // One in five is too large for the sheet.
        let large = if r.below(5) == 0 { 400.0 } else { 0.0 };
        let (w, h) = (r.within(40.0, 90.0) + large, r.within(40.0, 90.0));
        let p = |u: f64, v: f64| [x + u, y + v];
        match r.below(4) {
            0 => add(rect("", "CUT", [x, y], w, h)),
            1 => {
                // Loose pieces with a round corner, some drawn the other way.
                add(line("", "CUT", p(0.0, 0.0), p(w, 0.0)));
                add(line("", "CUT", p(w, h - 9.0), p(w, 0.0)));
                add(arc("", "CUT", p(w - 9.0, h - 9.0), 9.0, 0.0, 90.0));
                add(line("", "CUT", p(w - 9.0, h), p(0.0, h)));
                add(line("", "CUT", p(0.0, 0.0), p(0.0, h)));
            }
            2 => {
                let l = [
                    p(0.0, 0.0),
                    p(w, 0.0),
                    p(w, 36.0),
                    p(36.0, 36.0),
                    p(36.0, h),
                    p(0.0, h),
                ];
                add(polyline("", "CUT", &l, true));
            }
            _ => {
                // A slot: two straight edges and two bulges.
                let mut vertices = vec![[x + 18.0, y, 0.0, 0.0, 0.0]];
                vertices.push([x + w + 18.0, y, 1.0, 0.0, 0.0]);
                vertices.push([x + w + 18.0, y + 36.0, 0.0, 0.0, 0.0]);
                vertices.push([x + 18.0, y + 36.0, 1.0, 0.0, 0.0]);
                let closed = true;
                add(object("", "CUT", Geometry::Polyline { vertices, closed }));
            }
        }
        // Everything else keeps to a square that all four outlines have.
        let corner = r.within(18.0, 21.0);
        match r.below(4) {
            0 => {}
            1 => add(circle("", "CUT", p(corner, 14.0), r.within(1.0, 6.0))),
            2 => {
                add(arc("", "CUT", p(corner, 14.0), 5.0, 30.0, 200.0));
                add(arc("", "CUT", p(corner, 14.0), 5.0, 200.0, 30.0));
            }
            _ => {
                let geometry = Geometry::Ellipse {
                    center: p(corner, 14.0),
                    major: [5.0, r.within(-3.0, 3.0)],
                    ratio: r.within(0.2, 1.0),
                    start_deg: 0.0,
                    end_deg: 360.0,
                };
                add(object("", "CUT", geometry));
            }
        }
        if r.below(2) == 0 {
            add(line(
                "",
                "MARK",
                p(19.0, 24.0),
                p(30.0, r.within(24.0, 34.0)),
            ));
        }
        if r.below(2) == 0 {
            let mut o = text("", "MARK", p(20.0, 30.0));
            if let Geometry::Text {
                to, rotation_deg, ..
            } = &mut o.geometry
            {
                (*to, *rotation_deg) = (Some(p(28.0, 31.0)), 7.0);
            }
            add(o);
        }
        let mut handles: Vec<_> = own.iter().map(|o| o.handle.clone()).collect();
        handles.sort();
        parts.push(handles);
        objects.append(&mut own);
        x += w + 60.0;
    }
    // In no order.
    for i in (1..objects.len()).rev() {
        objects.swap(i, r.below(i as u64 + 1) as usize);
    }
    for o in &mut objects {
        o.geometry = scaled(&o.geometry, 1.0 / unit);
    }
    settings.sheet = settings.sheet.map(|v| v / unit);
    settings.gap /= unit;
    settings.margin /= unit;
    settings.unit_mm = unit;
    Order {
        objects,
        parts,
        settings,
    }
}

fn scaled(g: &Geometry, k: f64) -> Geometry {
    let s = |p: &P| [p[0] * k, p[1] * k];
    let mut out = g.clone();
    match &mut out {
        Geometry::Line { start, end } => (*start, *end) = (s(start), s(end)),
        Geometry::Arc { center, radius, .. } | Geometry::Circle { center, radius } => {
            (*center, *radius) = (s(center), *radius * k);
        }
        Geometry::Ellipse { center, major, .. } => (*center, *major) = (s(center), s(major)),
        Geometry::Polyline { vertices, .. } => {
            for v in vertices {
                (v[0], v[1]) = (v[0] * k, v[1] * k);
            }
        }
        Geometry::Text { at, to, height, .. } => {
            (*at, *to, *height) = (s(at), to.as_ref().map(s), *height * k);
        }
        _ => unreachable!(),
    }
    out
}

/// The same shape seen in a mirror that runs up through `x`.
fn mirrored(g: &Geometry, x: f64) -> Geometry {
    let m = |p: &P| [2.0 * x - p[0], p[1]];
    let mut out = g.clone();
    match &mut out {
        Geometry::Line { start, end } => (*start, *end) = (m(start), m(end)),
        Geometry::Circle { center, .. } => *center = m(center),
        Geometry::Arc {
            center,
            start_deg,
            end_deg,
            ..
        } => {
            *center = m(center);
            (*start_deg, *end_deg) = (180.0 - *end_deg, 180.0 - *start_deg);
        }
        Geometry::Ellipse { center, major, .. } => {
            (*center, *major) = (m(center), [-major[0], major[1]]);
        }
        Geometry::Polyline { vertices, .. } => {
            for v in vertices {
                (v[0], v[2]) = (2.0 * x - v[0], -v[2]);
            }
        }
        Geometry::Text {
            at,
            to,
            rotation_deg,
            ..
        } => {
            (*at, *to, *rotation_deg) = (m(at), to.as_ref().map(m), -*rotation_deg);
        }
        _ => unreachable!(),
    }
    out
}

fn whole_and_counted(seed: u64) {
    sound(order(seed), seed);
}

/// The same orders in metres on a map: Gauss-Krueger, UTM, Lambert-93 and as far as it goes.
#[test]
fn far_from_the_origin_nothing_changes() {
    let places = [
        [3_405_913.061, 5_980_096.546],
        [512_345.678, 4_812_345.123],
        [-652_381.257, 6_861_321.119],
        [1e7, -1e7],
        [9_999_999.973, 9_999_999.981],
    ];
    for seed in 0..60 {
        let mut order = order(1000 + seed);
        let metres = order.settings.unit_mm / 1000.0;
        let place = places[seed as usize % places.len()];
        for o in &mut order.objects {
            o.geometry = scaled(&o.geometry, metres);
            o.geometry = transform(&o.geometry, 0.0, place).unwrap();
        }
        let s = &mut order.settings;
        (s.unit_mm, s.seconds) = (1000.0, 0.02);
        s.sheet = s.sheet.map(|v| v * metres);
        (s.gap, s.margin) = (s.gap * metres, s.margin * metres);
        sound(order, 1000 + seed);
    }
}

fn sound(order: Order, seed: u64) {
    let Order {
        objects,
        mut parts,
        settings,
    } = order;
    let (prepared, layout) = run(&objects, &settings);
    assert_eq!(prepared.parts, parts.len(), "seed {seed}");
    assert_eq!(layout.asked, parts.len() * settings.copies as usize);
    let mut placed = std::collections::BTreeMap::<usize, Vec<String>>::new();
    for copy in &layout.copies {
        let mut members = copy.members.clone();
        members.sort();
        assert_eq!(placed.entry(copy.part).or_insert(members.clone()), &members);
        let of_part = layout.copies.iter().filter(|c| c.part == copy.part);
        assert_eq!(of_part.count(), settings.copies as usize);
    }
    for members in placed.values() {
        let at = parts
            .iter()
            .position(|p| p == members)
            .expect("a part as drawn");
        parts.remove(at);
    }
    // What is left are the ones that are too large.
    assert_eq!(layout.unplaced.len(), parts.len());

    let geometry = |handle: &str| {
        &objects
            .iter()
            .find(|o| o.handle == handle)
            .unwrap()
            .geometry
    };
    let honest = |c: &Copy, h: &str| transform(geometry(h), c.turn_deg, c.shift);
    check(&prepared, &layout, &honest).unwrap();
    let r = &mut Random(!seed);
    let Some(last) = (layout.copies.len() as u64).checked_sub(1) else {
        return;
    };
    let mut bad = |what: &str, change: &dyn Fn(&mut Layout, usize, usize)| {
        let mut layout = layout.clone();
        let copy = r.below(last + 1) as usize;
        let member = r.below(layout.copies[copy].members.len() as u64) as usize;
        change(&mut layout, copy, member);
        assert!(
            check(&prepared, &layout, &honest).is_err(),
            "{what}, seed {seed}"
        );
    };
    bad("a member missing", &|l, c, m| {
        drop(l.copies[c].members.remove(m))
    });
    bad("a member twice", &|l, c, m| {
        let again = l.copies[c].members[m].clone();
        l.copies[c].members.push(again);
    });
    bad("a copy missing", &|l, c, _| drop(l.copies.remove(c)));
    bad("a copy twice", &|l, c, _| {
        l.copies.push(l.copies[c].clone())
    });
    bad("a copy off the sheet", &|l, c, _| {
        l.copies[c].shift[1] += 1e4
    });
    bad("a copy on the wrong sheet", &|l, c, _| {
        l.copies[c].sheet += 1
    });
    // The right list, but one member written otherwise.
    for _ in 0..4 {
        let copy = r.below(last + 1) as usize;
        let member = r.below(layout.copies[copy].members.len() as u64) as usize;
        let (number, part) = (layout.copies[copy].number, layout.copies[copy].part);
        let handle = &layout.copies[copy].members[member];
        let here = |c: &Copy, h: &str| (c.number, c.part, h) == (number, part, handle.as_str());
        let mirror = |c: &Copy, h: &str| {
            let g = transform(geometry(h), c.turn_deg, c.shift)?;
            // About a line that isn't its own middle.
            Some(if here(c, h) {
                mirrored(&g, sample(&g)[0][0] + 0.7)
            } else {
                g
            })
        };
        assert!(
            check(&prepared, &layout, &mirror).is_err(),
            "mirrored, seed {seed}"
        );
        let unturned = |c: &Copy, h: &str| {
            let extra = if here(c, h) { 1.0 } else { 0.0 };
            transform(geometry(h), c.turn_deg + extra, c.shift)
        };
        assert!(
            check(&prepared, &layout, &unturned).is_err(),
            "turned, seed {seed}"
        );
        let gone = |c: &Copy, h: &str| honest(c, h).filter(|_| !here(c, h));
        assert!(
            check(&prepared, &layout, &gone).is_err(),
            "gone, seed {seed}"
        );
    }
}

macro_rules! orders {
    ($($name:ident $seed:expr),*) => { $(#[test] fn $name() {
        for i in 0..4 { whole_and_counted($seed * 100 + i); }
    })* };
}
orders!(orders_a 1, orders_b 2, orders_c 3, orders_d 4, orders_e 5, orders_f 6);

/// A plate with a notch in its upper edge, a round corner and a hole, all of it selected.
fn notched() -> Vec<Object> {
    let mut vertices: Vec<[f64; 5]> = [
        [0.0, 0.0],
        [120.0, 0.0],
        [120.0, 60.0],
        [100.0, 80.0],
        [80.0, 80.0],
        [80.0, 40.0],
        [50.0, 40.0],
        [50.0, 80.0],
        [0.0, 80.0],
    ]
    .map(|[x, y]| [x, y, 0.0, 0.0, 0.0])
    .to_vec();
    vertices[2][2] = (std::f64::consts::PI / 8.0).tan();
    let closed = true;
    let plate = Geometry::Polyline { vertices, closed };
    vec![
        object("P", "CUT", plate),
        circle("H", "CUT", [25.0, 40.0], 12.0),
    ]
}

/// How deep a point lies in that plate, less than 0 outside; its hole counts as plate.
fn depth(p: P) -> f64 {
    let [x, y] = p;
    let plate = x.min(120.0 - x).min(y).min(80.0 - y);
    let corner = if x > 100.0 && y > 60.0 {
        20.0 - away(p, [100.0, 60.0])
    } else {
        plate
    };
    let notch = (x - 50.0).min(80.0 - x).min(y - 40.0);
    plate.min(corner).min(-notch)
}

#[test]
fn whatever_lies_inside_and_is_not_selected_is_found() {
    let r = &mut Random(7);
    let (mut found, mut free, mut across) = (0, 0, 0);
    for i in 0..3000 {
        let at = [r.within(-30.0, 150.0), r.within(-30.0, 110.0)];
        let size = r.within(0.5, 40.0);
        let turn = r.within(0.0, 360.0);
        let arm = turned([size, 0.0], turn, at);
        let geometry = match r.below(6) {
            0 => Geometry::Line {
                start: at,
                end: arm,
            },
            1 => Geometry::Circle {
                center: at,
                radius: size / 2.0,
            },
            2 => Geometry::Arc {
                center: at,
                radius: size,
                start_deg: turn,
                end_deg: turn + r.within(5.0, 300.0),
            },
            3 => Geometry::Ellipse {
                center: at,
                major: turned([size, 0.0], turn, [0.0, 0.0]),
                ratio: r.within(0.05, 1.0),
                start_deg: 0.0,
                end_deg: 360.0,
            },
            4 => Geometry::Polyline {
                vertices: vec![
                    [at[0], at[1], r.within(-1.5, 1.5), 0.0, 0.0],
                    [arm[0], arm[1], 0.0, 0.0, 0.0],
                ],
                closed: r.below(2) == 0,
            },
            _ => text("", "X", at).geometry,
        };
        // A text is only where it stands.
        let anchor = usize::from(!matches!(geometry, Geometry::Text { .. })) * usize::MAX;
        let mut points = sample(&geometry);
        points.truncate(anchor.max(1));
        let fine = points.windows(2).flat_map(|w| {
            let on = |k: f64| {
                [
                    w[0][0] + k * (w[1][0] - w[0][0]),
                    w[0][1] + k * (w[1][1] - w[0][1]),
                ]
            };
            (0..=100).map(move |k| on(f64::from(k) / 100.0))
        });
        let all: Vec<f64> = fine.chain(points[..1].to_vec()).map(depth).collect();
        let deepest = all.iter().copied().fold(f64::MIN, f64::max);
        let farthest = all.iter().copied().fold(f64::MAX, f64::min);
        let mut objects = notched();
        let selected = r.below(2) == 0;
        let mut extra = object("X", "MARK", geometry.clone());
        extra.selected = selected;
        objects.insert(r.below(3) as usize, extra);
        let s = settings(&[("CUT", Role::Cut), ("MARK", Role::Mark)]);
        let result = prepare(&objects, &s);
        let is = |yes: bool| {
            assert_eq!(
                result.is_err(),
                yes,
                "{i}: {deepest} {farthest} {geometry:?}"
            )
        };
        if let Err(notices) = &result {
            assert!(notices.len() == 1 && notices[0].handles == ["X"]);
        }
        // Within a tenth of a millimetre of the edge it may be either.
        if deepest < -0.1 {
            free += 1;
            is(false);
            assert_eq!(result.unwrap().notes.len(), usize::from(selected));
        } else if deepest > 0.1 && farthest < -0.1 {
            across += 1;
            is(true);
        } else if farthest > 0.1 {
            found += 1;
            is(!selected);
        }
    }
    assert!(
        found > 300 && free > 300 && across > 300,
        "{found} {free} {across}"
    );
}

/// Shapes on a coarse grid, so that they touch, cross and repeat, with a mad number now and then.
/// `whole`: only such as close by themselves.
fn nonsense(r: &mut Random, whole: bool) -> Vec<Object> {
    let mad = r.below(if whole { 40 } else { 4 }) == 0;
    let v = |r: &mut Random| match (mad, r.below(60)) {
        (true, 0) => f64::NAN,
        (true, 1) => f64::INFINITY,
        (true, 2) => 1e300,
        (true, 3) => -1e9,
        (true, 4) => 1e-12,
        _ => 10.0 * r.below(5) as f64,
    };
    let p = |r: &mut Random| [v(r), v(r)];
    let degrees = |r: &mut Random| 45.0 * r.below(10) as f64 - 45.0;
    let shape = |r: &mut Random| match r.below(9) {
        _ if whole && r.below(9) > 2 => {
            let vertices = (0..2 + r.below(4)).map(|_| vertex(p(r), r)).collect();
            let closed = true;
            Geometry::Polyline { vertices, closed }
        }
        0 => text("", "", p(r)).geometry,
        1 | 2 => Geometry::Circle {
            center: p(r),
            radius: v(r),
        },
        3 => Geometry::Ellipse {
            center: p(r),
            major: p(r),
            ratio: 0.25 * r.below(6) as f64,
            start_deg: degrees(r),
            end_deg: degrees(r),
        },
        4 => Geometry::Arc {
            center: p(r),
            radius: v(r),
            start_deg: degrees(r),
            end_deg: degrees(r),
        },
        5 => Geometry::Spline {
            degree: 1 + r.below(4) as u32,
            control_points: (0..5).map(|_| p(r)).collect(),
            knots: (0..7 + r.below(4)).map(|k| (k / 2) as f64).collect(),
            weights: vec![],
            closed: false,
        },
        6 => Geometry::Polyline {
            vertices: (0..r.below(6)).map(|_| vertex(p(r), r)).collect(),
            closed: r.below(3) > 0,
        },
        _ => Geometry::Line {
            start: p(r),
            end: p(r),
        },
    };
    let mut objects = vec![];
    for i in 0..1 + r.below(7) {
        let layer = ["CUT", "CUT", "CUT", "MARK", "OTHER"][r.below(5) as usize];
        let mut o = object(&format!("{i}"), layer, shape(r));
        o.selected = r.below(6) > 0;
        objects.push(o);
    }
    objects
}

fn vertex([x, y]: P, r: &mut Random) -> [f64; 5] {
    [x, y, 0.5 * r.below(5) as f64 - 1.0, 0.0, 0.0]
}

#[test]
fn nonsense_is_refused_and_never_a_crash() {
    let r = &mut Random(11);
    let s = settings(&[
        ("CUT", Role::Cut),
        ("MARK", Role::Mark),
        ("OTHER", Role::LeaveOut),
    ]);
    for i in 0..6000 {
        let objects = nonsense(r, i % 2 == 0);
        guess_roles(&objects);
        if let Err(notices) = prepare(&objects, &s) {
            assert!(!notices.is_empty());
            for n in notices {
                assert!(!n.text.contains("mistake"), "{objects:#?}");
            }
        }
    }
}

#[test]
fn nonsense_that_can_be_cut_is_nested_soundly() {
    let r = &mut Random(12);
    let mut s = settings(&[
        ("CUT", Role::Cut),
        ("MARK", Role::Mark),
        ("OTHER", Role::LeaveOut),
    ]);
    (s.seconds, s.copies) = (0.02, 2);
    let (mut nested, mut refused) = (0, 0);
    while nested < 60 {
        let objects = nonsense(r, true);
        s.turning = [Turning::Any, Turning::Quarter][r.below(2) as usize];
        let Ok(prepared) = prepare(&objects, &s) else {
            continue;
        };
        match search(&prepared, &mut |_, _| {}) {
            Ok(layout) => {
                read(&objects, &s, &layout);
                nested += 1;
            }
            // The engine is stricter with an outline that nearly touches itself.
            Err(notices) => {
                assert!(
                    notices[0].text.starts_with("Part "),
                    "{notices:?}\n{objects:?}"
                );
                refused += 1;
            }
        }
    }
    assert!(refused < 6, "{refused}");
}

/// Outlines in outlines, up to four of them, each on any of three layers. Whatever nobody has
/// chosen and whatever is chosen afterwards: what lies in a cut outline is a hole or stops the nest.
#[test]
fn nothing_inside_a_cut_outline_is_ever_a_part() {
    let r = &mut Random(21);
    let (mut asked, mut nested, mut deep) = (0, 0, 0);
    for _ in 0..700 {
        let layers = 1 + r.below(3);
        let mut boxes: Vec<(P, f64)> = vec![];
        fn fill(boxes: &mut Vec<(P, f64)>, at: P, size: f64, depth: u64, r: &mut Random) {
            boxes.push((at, size));
            if depth < 3 {
                for k in 0..r.below(3) {
                    let inner = size * 0.35;
                    let x = at[0] + size * (0.1 + 0.45 * k as f64);
                    fill(boxes, [x, at[1] + size * 0.3], inner, depth + 1, r);
                }
            }
        }
        for k in 0..1 + r.below(2) {
            fill(&mut boxes, [2000.0 * k as f64, 0.0], 1000.0, 0, r);
        }
        let mut objects = vec![];
        for (i, (at, size)) in boxes.iter().enumerate() {
            let layer = ["A", "B", "C"][r.below(layers) as usize];
            let c = [at[0] + size / 2.0, at[1] + size / 2.0];
            objects.push(match r.below(3) {
                0 => circle(&format!("{i}"), layer, c, size / 2.0),
                1 => rect(&format!("{i}"), layer, *at, *size, *size),
                _ => {
                    let k = size / 4.0;
                    let ends = [
                        [k, 0.0],
                        [size - k, 0.0],
                        [*size, k],
                        [*size, *size],
                        [0.0, *size],
                        [0.0, k],
                    ];
                    polyline(
                        &format!("{i}"),
                        layer,
                        &ends.map(|p| [at[0] + p[0], at[1] + p[1]]),
                        true,
                    )
                }
            });
        }
        let mut s = settings(&[]);
        s.roles = guess_roles(&objects);
        let open: Vec<&str> = ["A", "B", "C"]
            .into_iter()
            .filter(|l| objects.iter().any(|o| o.layer == *l) && !s.roles.contains_key(*l))
            .collect();
        let inside = |i: usize, j: usize| {
            let ((a, s), (b, t)) = (boxes[i], boxes[j]);
            i != j && a[0] > b[0] && a[1] > b[1] && a[0] + s < b[0] + t && a[1] + s < b[1] + t
        };
        let mut sound = |s: &Settings| {
            let Ok(p) = prepare(&objects, s) else {
                deep += 1;
                return;
            };
            nested += 1;
            for part in 0..p.parts {
                let own: Vec<usize> = p.members(part).map(|h| h.parse().unwrap()).collect();
                let outer = (own.iter().copied())
                    .find(|&i| {
                        s.roles[&objects[i].layer] == Role::Cut
                            && !own.iter().any(|&j| inside(i, j))
                    })
                    .unwrap();
                let cut = |j: &usize| s.roles[&objects[*j].layer] == Role::Cut;
                let around = (0..boxes.len()).filter(cut).find(|&j| inside(outer, j));
                assert_eq!(around, None, "{objects:?} {:?}", s.roles);
            }
        };
        if !open.is_empty() {
            asked += 1;
            assert!(
                prepare(&objects, &s).is_err(),
                "nobody was asked: {objects:?}"
            );
            for l in open {
                let role = [Role::Cut, Role::Mark, Role::LeaveOut][r.below(3) as usize];
                s.roles.insert(l.into(), role);
            }
        }
        sound(&s);
    }
    assert!(
        asked > 100 && nested > 100 && deep > 100,
        "{asked} {nested} {deep}"
    );
}

/// Frames, plates, holes and countersinks on three layers in any order, some of it not selected.
/// The person answers our questions truthfully, by any answer that is true, and follows the advice
/// to leave out the frame. No plate loses a hole by it, and no hole its plate.
#[test]
fn a_true_answer_never_costs_a_part() {
    let r = &mut Random(31);
    let (mut nested, mut stopped) = (0, 0);
    for _ in 0..3000 {
        let on = |r: &mut Random| ["A", "B", "C"][r.below(3) as usize];
        let (frame, plates, holes, sinks) = (on(r), on(r), on(r), on(r));
        let has_frame = r.below(4) > 0;
        let some = r.below(3) == 0;
        let mut objects = vec![];
        if has_frame {
            objects.push(rect("F", frame, [-50.0, -50.0], 1000.0, 400.0));
        }
        let mut whole = vec![];
        for i in 0..1 + r.below(3) {
            let x = 300.0 * i as f64;
            objects.push(rect(&format!("P{i}"), plates, [x, 0.0], 200.0, 100.0));
            let mut own = vec![format!("P{i}")];
            for k in 0..r.below(3) {
                let at = [x + 40.0 + 80.0 * k as f64, 50.0];
                own.push(format!("H{i}{k}"));
                objects.push(circle(&own[own.len() - 1], holes, at, 8.0));
                if r.below(4) == 0 {
                    objects.push(circle(&format!("S{i}{k}"), sinks, at, 15.0));
                }
            }
            whole.push(own);
        }
        // Only the plates are selected, or everything.
        if some {
            let chosen = |o: &Object| o.handle.starts_with('P');
            objects.iter_mut().for_each(|o| o.selected = chosen(o));
        }
        let has = |layer: &str, what: char| {
            let mut own = objects.iter().filter(|o| o.layer == layer);
            own.any(|o| o.handle.starts_with(what))
        };
        let mut s = settings(&[]);
        s.roles = guess_roles(&objects);
        for layer in ["A", "B", "C"] {
            let selected = objects.iter().any(|o| o.layer == layer && o.selected);
            let all = [
                ('F', Role::LeaveOut),
                ('P', Role::Cut),
                ('H', Role::Cut),
                ('S', Role::Mark),
            ];
            let truths: Vec<Role> = (all.into_iter())
                .filter(|(what, _)| has(layer, *what))
                .map(|(_, role)| role)
                .collect();
            if !selected {
                // The panel's own answer, or the advice about a frame.
                let role = if has(layer, 'F') {
                    Role::LeaveOut
                } else {
                    Role::Mark
                };
                s.roles.insert(layer.into(), role);
            } else if !s.roles.contains_key(layer) {
                let answer = truths[r.below(truths.len() as u64) as usize];
                s.roles.insert(layer.into(), answer);
            }
        }
        let Ok(prepared) = prepare(&objects, &s) else {
            stopped += 1;
            continue;
        };
        nested += 1;
        for part in 0..prepared.parts {
            let own: Vec<&str> = prepared.members(part).collect();
            // A frame that is taken for a part shows in what was understood.
            if own.contains(&"F") {
                assert!(prepared.understood.starts_with("1 part, "));
                continue;
            }
            let plate = whole.iter().find(|w| own.contains(&w[0].as_str()));
            let plate = plate.unwrap_or_else(|| panic!("a loose hole: {own:?} {objects:?} {s:?}"));
            for hole in plate {
                assert!(
                    own.contains(&hole.as_str()),
                    "{hole} is gone: {objects:?} {s:?}"
                );
            }
        }
        if s.roles.get(frame) == Some(&Role::LeaveOut) && has_frame {
            let says = format!("inside an outline on layer {frame} that is left out.");
            assert!(
                prepared.understood.contains(&says),
                "{}",
                prepared.understood
            );
        }
    }
    assert!(nested > 300 && stopped > 300, "{nested} {stopped}");
}

/// Plates of any size, turned any way, whose four sides don't meet or of which one is missing, with
/// holes in them, among whole plates. Whatever the person chooses for them, no hole is nested by
/// itself unless they are left out, and then that is said.
#[test]
fn open_plates_never_lose_their_holes() {
    let r = &mut Random(47);
    let (mut asked, mut told) = (0, 0);
    for n in 0..500 {
        let between = |r: &mut Random, a: f64, b: f64| a + (b - a) * r.below(1000) as f64 / 999.0;
        let (w, h) = (between(r, 60.0, 500.0), between(r, 60.0, 300.0));
        let gap = between(r, 0.0, 0.2) * f64::min(w, h);
        let ends = [
            ([gap, 0.0], [w - gap, 0.0]),
            ([w, gap], [w, h - gap]),
            ([w - gap, h], [gap, h]),
            ([0.0, h - gap], [0.0, gap]),
        ];
        // A missing side leaves corners that meet, or none.
        let missing = if gap < 6.0 || r.below(2) == 0 {
            r.below(4) as usize
        } else {
            4
        };
        let mut objects: Vec<Object> = (0..4)
            .filter(|i| *i != missing)
            .map(|i| line(&format!("L{i}"), "OUTER", ends[i].0, ends[i].1))
            .collect();
        for i in 0..2 + r.below(4) {
            let radius = between(r, 2.0, 0.1 * f64::min(w, h));
            let least = radius + 0.05 * f64::min(w, h) + 0.7 * gap;
            let at = [between(r, least, w - least), between(r, least, h - least)];
            objects.push(circle(&format!("H{i}"), "HOLES", at, radius));
        }
        let lines = 4 - usize::from(missing < 4);
        for i in 0..r.below(3) {
            let at = [w + 20.0 + 80.0 * i as f64, between(r, -100.0, 100.0)];
            objects.push(rect(&format!("P{i}"), "HOLES", at, 60.0, 90.0));
        }
        let turn = between(r, 0.0, 360.0);
        for o in &mut objects {
            o.geometry = transform(&o.geometry, turn, [1000.0, -300.0]).unwrap();
        }
        let has_question = proposals(&objects)["OUTER"].role.is_err();
        assert!(
            has_question,
            "{n}: {w} x {h}, gap {gap}, without {missing}: {objects:?}"
        );
        let selected = r.below(2) == 0;
        objects[..lines]
            .iter_mut()
            .for_each(|o| o.selected = selected);
        for role in [Role::Cut, Role::Mark] {
            let s = settings(&[("OUTER", role), ("HOLES", Role::Cut)]);
            match prepare(&objects, &s) {
                Err(notices) => {
                    asked += usize::from(notices[0].text.contains("A plate: close its corners"));
                }
                Ok(p) => {
                    let says = "inside lines on layer OUTER that are not selected.";
                    assert!(!selected && p.understood.contains(says), "{}", p.understood);
                    told += 1;
                }
            }
        }
        let s = settings(&[("OUTER", Role::LeaveOut), ("HOLES", Role::Cut)]);
        if let Ok(p) = prepare(&objects, &s) {
            // Its corners meet nearly, or they don't.
            let said = [
                "on layer OUTER, which are left out",
                "lines on layer OUTER that are left out",
            ];
            assert!(
                said.iter().any(|s| p.understood.contains(s)),
                "{}",
                p.understood
            );
        }
    }
    assert!(asked > 350 && told > 300, "{asked} {told}");
}

/// Whole plates in rows and columns with their dimensions on two sides, centre lines through their
/// holes, bend lines and a title block: nothing goes round a plate, so nothing is asked.
#[test]
fn what_lies_beside_plates_is_a_mark() {
    let r = &mut Random(53);
    let mut wrong = vec![];
    for n in 0..500 {
        let between = |r: &mut Random, a: f64, b: f64| a + (b - a) * r.below(1000) as f64 / 999.0;
        let mut objects = vec![];
        // The dimensions of its neighbours may go round a plate, and only their name tells.
        let alone = r.below(2) == 0;
        let (columns, rows) = if alone {
            (1, 1)
        } else {
            (1 + r.below(4), 1 + r.below(3))
        };
        let dims = ["DIM", "A1"][usize::from(alone)];
        let opposite = r.below(3) == 0;
        let (off, room) = (between(r, 8.0, 25.0), between(r, 30.0, 80.0));
        let mut add = |layer: &str, a: P, b: P| {
            let handle = format!("X{}", objects.len());
            objects.push(line(&handle, layer, a, b));
        };
        let mut plates = vec![];
        for (i, j) in (0..columns).flat_map(|i| (0..rows).map(move |j| (i, j))) {
            let (w, h) = (between(r, 80.0, 250.0), between(r, 80.0, 200.0));
            let [x, y] = [(250.0 + room) * i as f64, (200.0 + room) * j as f64];
            plates.push(rect(&format!("P{i}{j}"), "CUT", [x, y], w, h));
            let (past, near) = (off + 3.0, 2.0);
            // Below, and to the left or above, and a little longer than the plate.
            add(dims, [x - 1.0, y - off], [x + w + 1.0, y - off]);
            add(dims, [x, y - near], [x, y - past]);
            add(dims, [x + w, y - near], [x + w, y - past]);
            if opposite {
                add(dims, [x - 1.0, y + h + off], [x + w + 1.0, y + h + off]);
                add(dims, [x, y + h + near], [x, y + h + past]);
                add(dims, [x + w, y + h + near], [x + w, y + h + past]);
            } else {
                add(dims, [x - off, y], [x - off, y + h]);
                add(dims, [x - near, y], [x - past, y]);
                add(dims, [x - near, y + h], [x - past, y + h]);
            }
            let at = [
                x + between(r, 15.0, w - 15.0),
                y + between(r, 15.0, h - 15.0),
            ];
            plates.push(circle(&format!("H{i}{j}"), "HOLES", at, 8.0));
            let by = between(r, 10.0, 150.0);
            add("AXIS", [at[0] - by, at[1]], [at[0] + by, at[1]]);
            add("AXIS", [at[0], at[1] - by], [at[0], at[1] + by]);
            let at = x + between(r, 10.0, w - 10.0);
            add("K", [at, y], [at, y + h]);
        }
        let end = (250.0 + room) * columns as f64;
        for i in 0..5 {
            add(
                "TITLE",
                [end, 10.0 * f64::from(i)],
                [end + 120.0, 10.0 * f64::from(i)],
            );
        }
        add("TITLE", [end, 0.0], [end, 40.0]);
        objects.extend(plates);
        let turn = between(r, 0.0, 360.0);
        for o in &mut objects {
            o.geometry = transform(&o.geometry, turn, [0.0, 0.0]).unwrap();
        }
        for (layer, p) in proposals(&objects) {
            if !["CUT", "HOLES"].contains(&layer.as_str()) && p.role != Ok(Role::Mark) {
                wrong.push((n, columns, rows, opposite, layer));
            }
        }
    }
    assert!(wrong.is_empty(), "{} {wrong:?}", wrong.len());
}
