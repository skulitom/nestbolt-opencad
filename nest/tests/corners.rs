//! Plates whose corners don't meet, with something else drawn over a corner, or with cuts in what is
//! cut from them: whatever is selected, their holes never become parts without a word.
mod common;
use common::follow::*;
use common::*;
use nest::*;

/// Four sides that stop `gap` before each corner.
fn sides(of: &str, layer: &str, [x, y]: P, w: f64, h: f64, gap: f64) -> Vec<Object> {
    let (r, t) = (x + w, y + h);
    let lines = [
        ([x + gap, y], [r - gap, y]),
        ([r, y + gap], [r, t - gap]),
        ([r - gap, t], [x + gap, t]),
        ([x, t - gap], [x, y + gap]),
    ];
    let side = |(k, (a, b)): (usize, (P, P))| line(&format!("{of}{k}"), layer, a, b);
    lines.into_iter().enumerate().map(side).collect()
}

fn plate() -> Vec<Object> {
    sides("P", "PLATE", [0.0, 0.0], 600.0, 300.0, 12.0)
}

fn discs() -> Vec<Object> {
    let at = [[60.0, 60.0], [540.0, 60.0], [300.0, 250.0]];
    let disc = |(k, at)| circle(&format!("H{k}"), "HOLES", at, 10.0);
    at.into_iter().enumerate().map(disc).collect()
}

fn of(objects: &[Object], roles: &[(&str, Role)]) -> Result<Prepared, Vec<Notice>> {
    let mut s = settings(roles);
    s.sheet = [3000.0, 2000.0];
    prepare(objects, &s)
}

fn said(objects: &[Object], roles: &[(&str, Role)]) -> String {
    of(objects, roles)
        .unwrap_or_else(|n| panic!("{n:?}"))
        .understood
}

fn refused(objects: &[Object], roles: &[(&str, Role)]) -> Vec<Notice> {
    match of(objects, roles) {
        Ok(prepared) => panic!("{}", prepared.understood),
        Err(notices) => notices,
    }
}

/// The side of a plate goes on beyond what is drawn over its corner.
#[test]
fn a_circle_over_a_corner_hides_no_plate() {
    let bubble = |at: P, r: f64| circle(&format!("X{r}{at:?}"), "DETAIL", at, r);
    let small = || {
        let holes =
            [[55.0, 40.0], [30.0, 45.0]].map(|at| circle(&format!("H{at:?}"), "HOLES", at, 4.0));
        [
            &sides("P", "PLATE", [0.0, 0.0], 80.0, 60.0, 5.0)[..],
            &holes,
        ]
        .concat()
    };
    let large = || [plate(), discs()].concat();
    let over = |x: f64, y: f64| rect("X", "DETAIL", [x, y], -2.0 * x - 40.0, -2.0 * y - 40.0);
    for (what, objects, holes, others) in [
        ("one circle", large(), 3, vec![bubble([0.0, 0.0], 45.0)]),
        (
            "two circles",
            large(),
            3,
            vec![bubble([0.0, 0.0], 45.0), bubble([600.0, 300.0], 45.0)],
        ),
        (
            "another part",
            large(),
            3,
            vec![rect("X", "DETAIL", [-300.0, -260.0], 340.0, 300.0)],
        ),
        (
            "more than half of two sides",
            small(),
            2,
            vec![bubble([0.0, 0.0], 45.0)],
        ),
        // Only the box of a block is known, and most of it may be empty.
        (
            "the box of a block over two sides",
            small(),
            2,
            vec![
                object(
                    "X",
                    "DETAIL",
                    unsupported("block", Some([-90.0, -90.0, 20.0, 90.0]), true),
                ),
                object(
                    "Y",
                    "DETAIL",
                    unsupported("block", Some([-90.0, -90.0, 90.0, 30.0]), true),
                ),
            ],
        ),
        (
            "a long part over one side",
            small(),
            2,
            vec![over(-20.0, -40.0)],
        ),
    ] {
        for selected in [false, true] {
            let mut others = others.clone();
            others.iter_mut().for_each(|o| o.selected = selected);
            let all = [&objects[..], &others].concat();
            let with = |role| {
                [
                    ("PLATE", role),
                    ("HOLES", Role::Cut),
                    ("DETAIL", Role::LeaveOut),
                ]
            };
            let notices = refused(&all, &with(Role::Mark));
            let says = format!("{holes} parts lie inside lines on layer PLATE that don't meet.");
            assert!(
                notices[0].text.starts_with(&says),
                "{what}: {}",
                notices[0].text
            );
            let says = format!("{holes} parts lie inside lines on layer PLATE that are left out.");
            let text = said(&all, &with(Role::LeaveOut));
            assert!(text.contains(&says), "{what}: {text}");
            if !selected {
                let reason = format!("Goes round {holes} others but isn't closed.");
                let found = proposals(&all);
                let question = found["PLATE"].role.as_ref().expect_err(what);
                assert_eq!(question.reason, reason, "{what}");
            }
        }
    }
}

/// Plates of an assembly lap over each other, and so a whole side of one may lie in another.
#[test]
fn plates_over_the_sides_hide_no_plate() {
    let roles = |role| [("PLATE", role), ("HOLES", Role::Cut)];
    let over = |x: f64, y: f64, w: f64, h: f64| {
        unselected(rect(&format!("X{x}{y}"), "OTHER", [x, y], w, h))
    };
    let ends = [
        over(-570.0, 0.0, 600.0, 300.0),
        over(570.0, 0.0, 600.0, 300.0),
    ];
    let sides = [
        over(-20.0, -270.0, 640.0, 300.0),
        over(-20.0, 270.0, 640.0, 300.0),
    ];
    let drawn = |others: &[&[Object]]| [&plate()[..], &discs(), &others.concat()].concat();
    // Two sides left are a good part of a plate.
    for others in [&ends, &sides] {
        let all = drawn(&[others]);
        let question = proposals(&all)["PLATE"].role.clone().expect_err("a plate");
        assert_eq!(question.reason, "Goes round 3 others but isn't closed.");
        let notices = refused(&all, &roles(Role::Mark));
        assert!(
            notices[0].text.contains("on layer PLATE that don't meet"),
            "{}",
            notices[0].text
        );
    }
    // Nothing left may be another plate's bend lines: no question, and never no word.
    let mut all = drawn(&[&ends, &sides]);
    assert_eq!(proposals(&all)["PLATE"].role, Ok(Role::Mark));
    let text = said(&all, &roles(Role::Mark));
    let says = "3 parts lie inside lines on layer PLATE that run through other outlines. If they are holes, close the corners of their plate.";
    assert!(text.ends_with(says), "{text}");
    let text = said(&all, &roles(Role::LeaveOut));
    assert!(
        text.ends_with("3 parts lie inside lines on layer PLATE that are left out."),
        "{text}"
    );
    // Partly selected it is said once.
    all[0].selected = false;
    let text = said(&all, &roles(Role::Mark));
    assert_eq!(text.matches("lie inside").count(), 1, "{text}");
    assert!(
        text.contains("on layer PLATE that are not selected"),
        "{text}"
    );
}

/// Plates whose corners don't meet, with one to four other outlines laid over their edges.
#[test]
fn whatever_lies_over_the_edges_the_holes_are_told() {
    let r = &mut Random(1234);
    let (mut stopped, mut told) = (0, 0);
    for n in 0..800 {
        let (w, h) = (r.within(250.0, 700.0), r.within(180.0, 400.0));
        let mut objects = sides("P", "PLATE", [0.0, 0.0], w, h, r.within(6.0, 25.0));
        let at = [[50.0, 50.0], [w - 50.0, 50.0], [0.5 * w, h - 50.0]];
        for (k, at) in at.into_iter().enumerate() {
            objects.push(circle(&format!("H{k}"), "HOLES", at, 10.0));
        }
        for k in 0..1 + n % 4 {
            // Each reaches some way in, and covers a part of the side or all of it.
            let (into, deep) = (r.within(2.0, 30.0), r.within(20.0, 200.0));
            let (from, long) = (r.within(-0.3, 0.5), r.within(0.3, 1.6));
            let (at, [u, v]) = match r.below(4) {
                0 => ([from * w, into - deep], [long * w, deep]),
                1 => ([from * w, h - into], [long * w, deep]),
                2 => ([into - deep, from * h], [deep, long * h]),
                _ => ([w - into, from * h], [deep, long * h]),
            };
            objects.push(unselected(rect(&format!("X{k}"), "OTHER", at, u, v)));
        }
        for (selected, role, lines) in [
            (true, Role::Mark, "that run through other outlines"),
            (true, Role::LeaveOut, "that are left out"),
            (false, Role::Mark, "that are not selected"),
        ] {
            objects[..4].iter_mut().for_each(|o| o.selected = selected);
            match of(&objects, &[("PLATE", role), ("HOLES", Role::Cut)]) {
                Ok(prepared) => {
                    let says = format!("3 parts lie inside lines on layer PLATE {lines}.");
                    let text = prepared.understood;
                    assert!(text.contains(&says), "{n}, {role:?}: {text}");
                    told += 1;
                }
                Err(notices) => {
                    let text = &notices[0].text;
                    assert!(role == Role::Mark && selected, "{n}, {role:?}: {text}");
                    let says = "3 parts lie inside lines on layer PLATE that don't meet.";
                    assert!(text.starts_with(says), "{n}: {text}");
                    stopped += 1;
                }
            }
        }
    }
    assert!(told > 1600 && stopped > 700, "{told} {stopped}");
}

/// A plate whose four sides lie in other outlines may be their bend lines, so nobody is asked. Then
/// it is told, whatever else ends at its corners and takes the sides away from what is looked at.
#[test]
fn a_question_that_is_not_asked_is_told() {
    let r = &mut Random(4321);
    let (mut asked, mut told) = (0, 0);
    for n in 0..500 {
        let (w, h) = (r.within(150.0, 700.0), r.within(120.0, 400.0));
        let mut objects = sides("P", "PLATE", [0.0, 0.0], w, h, r.within(3.0, 25.0));
        for side in objects.clone() {
            let Geometry::Line { start, end } = side.geometry else {
                continue;
            };
            for [x, y] in [start, end] {
                // Lines of somebody else begin near each end of a side.
                for _ in 0..r.below(4) {
                    let from = [x + r.within(-3.0, 3.0), y + r.within(-3.0, 3.0)];
                    let away = |v: f64, size: f64| if v < 0.5 * size { -1.0 } else { 1.0 };
                    let (u, v) = (r.within(0.0, 30.0), r.within(3.0, 30.0));
                    let to = [from[0] + away(x, w) * u, from[1] + away(y, h) * v];
                    let handle = format!("D{}", objects.len());
                    objects.push(unselected(line(&handle, "A1", from, to)));
                }
            }
        }
        for (k, at) in [[45.0, 45.0], [w - 45.0, 45.0], [0.5 * w, h - 45.0]]
            .into_iter()
            .enumerate()
        {
            objects.push(circle(&format!("H{k}"), "HOLES", at, 8.0));
        }
        for (k, into) in [25.0, 25.0, 25.0, r.within(2.0, 30.0)]
            .into_iter()
            .enumerate()
        {
            let [x, y, u, v] = [
                [-20.0, into - 100.0, w + 40.0, 100.0],
                [-20.0, h - into, w + 40.0, 100.0],
                [into - 100.0, -20.0, 100.0, h + 40.0],
                [w - into, r.within(-20.0, 0.5 * h), 100.0, h],
            ][k];
            objects.push(unselected(rect(&format!("X{k}"), "OTHER", [x, y], u, v)));
        }
        if proposals(&objects)["PLATE"].role.is_err() {
            asked += 1;
            continue;
        }
        for role in [Role::Mark, Role::LeaveOut] {
            if let Ok(prepared) = of(&objects, &[("PLATE", role), ("HOLES", Role::Cut)]) {
                let text = prepared.understood;
                let mut sentences = text
                    .split(". ")
                    .filter(|s| s.contains("3 parts lie inside"));
                let is_told = sentences.any(|s| s.contains("on layer PLATE"));
                assert!(is_told, "{n}, {role:?}: {text}");
                // What is left out was answered for.
                let is_open = text.contains("run through other outlines");
                assert!(!(is_open && role == Role::LeaveOut), "{n}: {text}");
                told += 1;
            }
        }
    }
    assert!(asked > 10 && told > 400, "{asked} {told}");
}

/// A plate without holes, its ends a little apart, in a frame. A line that ends at one of them makes
/// no mark of it: the frame would be the part.
#[test]
fn a_line_at_a_corner_makes_no_mark_of_a_plate() {
    let asks = |what: &str, plate: &[Object]| {
        let frame = [rect("F", "FRAME", [-60.0, -60.0], 720.0, 420.0)];
        let found = proposals(&[plate, &frame].concat());
        assert!(found.values().any(|p| p.role.is_err()), "{what}");
    };
    for gap in [0.1, 0.3, 0.45] {
        let stray = |k: &str, [x, y]: P, by: f64| line(k, "PLATE", [x, y], [x + by, y + by]);
        let corner = [-0.3 * gap, -0.3 * gap];
        let long = vec![stray("S", corner, -20.0)];
        let two = [&long[..], &[stray("T", [600.0, 300.0], 20.0)]].concat();
        // Both ends of a line shorter than the gap are one point with the corner.
        let short = vec![stray("S", corner, -0.3 * gap)];
        for (what, strays) in [
            ("no line", vec![]),
            ("a line", long.clone()),
            ("two lines", two),
            ("a short line", short),
        ] {
            let plate = sides("P", "PLATE", [0.0, 0.0], 600.0, 300.0, gap);
            asks(&format!("{gap}, {what}"), &[plate, strays].concat());
        }
        // Outlines of one or two pieces.
        let open = [
            [gap, 0.0],
            [600.0, 0.0],
            [600.0, 300.0],
            [0.0, 300.0],
            [0.0, gap],
        ];
        let one = vec![polyline("P", "PLATE", &open, false)];
        let halves = vec![
            polyline("P", "PLATE", &open[..3], false),
            polyline(
                "Q",
                "PLATE",
                &[[600.0 - gap, 300.0], open[3], open[4]],
                false,
            ),
        ];
        let off = (gap / 100.0).to_degrees();
        let arcs = vec![
            arc("P", "PLATE", [100.0, 100.0], 100.0, 180.0 + off, 360.0),
            arc("Q", "PLATE", [100.0, 100.0], 100.0, 0.0, 180.0),
        ];
        let at_arcs = vec![stray("S", [-0.3 * gap, 100.0], -20.0)];
        for (what, plate, strays) in [
            ("one polyline", one, long.clone()),
            ("two polylines", halves, long),
            ("two arcs", arcs, at_arcs),
        ] {
            asks(&format!("{gap}, {what}"), &[plate, strays].concat());
        }
    }
}

/// Whole sides of a small plate are shorter than ends may be apart that are meant to meet. They go
/// round its hole all the same, on one layer or on two.
#[test]
fn the_short_sides_of_a_small_plate_count() {
    for (w, h, gap) in [(8.0, 6.0, 1.0), (12.0, 5.0, 1.8), (12.0, 6.0, 1.8)] {
        for strays in 0..2 {
            let mut all = sides("P", "PLATE", [0.0, 0.0], w, h, gap);
            for k in [1, 3] {
                all[k].layer = "SIDES".into();
            }
            if strays > 0 {
                all.push(line("S", "PLATE", [-0.2, -0.2], [-9.0, -4.0]));
            }
            all.push(circle("H", "HOLES", [0.5 * w, 0.5 * h], 0.5));
            let roles = [
                ("PLATE", Role::Mark),
                ("SIDES", Role::Mark),
                ("HOLES", Role::Cut),
            ];
            let text = &refused(&all, &roles)[0].text;
            assert!(text.contains("lies inside"), "{w} x {h}, {strays}: {text}");
        }
    }
}

/// What has cuts in it may still be a hole itself.
#[test]
fn holes_with_cuts_in_them_are_told() {
    let figure = |x: f64| {
        let one = |h: &str, [x, y]: P, w, k| rect(&format!("{h}{x}"), "CUT", [x, y], w, k);
        let inner = |y: f64| one(&format!("I{y}"), [x + 25.0, y], 50.0, 50.0);
        vec![one("H", [x, 60.0], 100.0, 180.0), inner(80.0), inner(170.0)]
    };
    let cup = |x: f64| [17.5, 2.5].map(|r| circle(&format!("H{x}{r}"), "CUT", [x, 60.0], r));
    let opening = |pieces: &[[f64; 4]]| {
        let piece = |[x, y, w, h]: &[f64; 4]| rect(&format!("I{x}"), "CUT", [*x, *y], *w, *h);
        let hole = rect("H", "CUT", [100.0, 60.0], 300.0, 180.0);
        [hole]
            .into_iter()
            .chain(pieces.iter().map(piece))
            .collect::<Vec<_>>()
    };
    let large = opening(&[[120.0, 80.0, 80.0, 60.0], [260.0, 80.0, 80.0, 60.0]]);
    for (what, holes, count) in [
        ("the figures 88", [figure(100.0), figure(350.0)].concat(), 2),
        (
            "cups of 35 with a pilot hole",
            [cup(60.0), cup(300.0), cup(540.0)].concat(),
            3,
        ),
        ("an opening with two pieces", large, 1),
        (
            "one with a small piece",
            opening(&[[120.0, 80.0, 15.0, 15.0]]),
            1,
        ),
    ] {
        let lie = if count == 1 {
            "1 part lies".into()
        } else {
            format!("{count} parts lie")
        };
        for picked in 0..3 {
            // None of the plate's sides is selected, or some.
            let mut sides = plate();
            sides
                .iter_mut()
                .skip(picked)
                .for_each(|o| o.selected = false);
            let text = said(
                &[sides, holes.clone()].concat(),
                &[("PLATE", Role::Mark), ("CUT", Role::Cut)],
            );
            let says = format!("{lie} inside lines on layer PLATE that are not selected.");
            assert!(text.contains(&says), "{what}: {text}");
        }
        let all = [plate(), holes.clone()].concat();
        let text = said(&all, &[("PLATE", Role::LeaveOut), ("CUT", Role::Cut)]);
        assert!(
            text.contains(&format!(
                "{lie} inside lines on layer PLATE that are left out."
            )),
            "{what}: {text}"
        );
        // Not one sentence for the real dimensions of a plate, but one for a plate drawn there. With
        // another line at a corner it looks like dimensions, and the holes have to tell.
        let on = "COTE GAUCHE";
        let fork = line("B", on, [12.0, 0.0], [40.0, 25.0]);
        for fork in [vec![], vec![fork]] {
            if what == "one with a small piece" && !fork.is_empty() {
                continue;
            }
            let plate = sides("P", on, [0.0, 0.0], 600.0, 300.0, 12.0);
            let all = [plate, fork, holes.clone()].concat();
            let text = said(&all, &[(on, Role::Mark), ("CUT", Role::Cut)]);
            let says = format!("{lie} inside lines on layer {on}, which are taken for dimensions.");
            assert!(text.contains(&says), "{what}: {text}");
        }
    }
}

/// Lines of somebody else that begin at the corners of a plate take nothing from it.
#[test]
fn a_selected_plate_stays_one_with_dimensions_at_its_corners() {
    for (gap, off) in [(0.3, 0.5), (1.0, 1.0), (2.0, 2.0)] {
        let plate = sides("P", "PLATE", [0.0, 0.0], 600.0, 300.0, gap);
        let dimensions = [
            ([0.0, -off], [0.0, -17.0]),
            ([600.0, -off], [600.0, -17.0]),
            ([0.0, -15.0], [600.0, -15.0]),
        ];
        let dimension = |(k, (a, b))| unselected(line(&format!("D{k}"), "A1", a, b));
        let dimensions: Vec<Object> = dimensions.into_iter().enumerate().map(dimension).collect();
        let all = [plate, discs(), dimensions].concat();
        let notices = refused(&all, &[("PLATE", Role::Mark), ("HOLES", Role::Cut)]);
        assert!(
            notices[0].text.contains("on layer PLATE (not set to Cut)"),
            "{}",
            notices[0].text
        );
        assert_eq!(notices[0].handles, ["P0", "P1", "P2", "P3"]);
        let text = said(&all, &[("PLATE", Role::LeaveOut), ("HOLES", Role::Cut)]);
        assert!(
            text.contains("3 parts lie inside") && text.contains("left out."),
            "{text}"
        );
        // Two sides of it are no plate. The sentence is about the lines that are not selected.
        let mut all = all;
        all[2..4].iter_mut().for_each(|o| o.selected = false);
        let prepared = of(&all, &[("PLATE", Role::Mark), ("HOLES", Role::Cut)]);
        let prepared = prepared.unwrap_or_else(|n| panic!("{n:?}"));
        let warning = &prepared.warnings[0];
        let says = "3 parts lie inside lines on layer PLATE that are not selected.";
        assert!(warning.text.starts_with(says), "{}", warning.text);
        assert!(
            warning
                .handles
                .iter()
                .all(|h| !["P0", "P1"].contains(&h.as_str()))
        );
    }
}

/// A plate that is left out with its holes reaches into another part: that is said, although its
/// corners are open. The dimensions of a part reach into it too, and there is nothing to say.
#[test]
fn a_plate_that_reaches_into_a_part_is_said_to_stay() {
    let part = circle("X", "DETAIL", [0.0, 0.0], 30.0);
    let hole = circle("H", "0", [200.0, 200.0], 12.0);
    let plate = sides("P", "0", [0.0, 0.0], 400.0, 300.0, 3.0);
    let roles = [("0", Role::LeaveOut), ("DETAIL", Role::Cut)];
    let text = said(&[&plate[..], &[part.clone(), hole]].concat(), &roles);
    assert!(
        text.ends_with("1 outline inside your parts is left out (layer 0)."),
        "{text}"
    );
    let text = said(&[&plate[..], &[part]].concat(), &roles);
    assert!(text.ends_with("with 0 holes."), "{text}");
}

/// A slot of lines and arcs that was forgotten is a hole like a round one.
#[test]
fn a_forgotten_slot_is_not_for_leaving_out() {
    let mut objects = vec![];
    for i in 0..2 {
        let x = 300.0 * f64::from(i);
        objects.push(rect(&format!("P{i}"), "CUT", [x, 0.0], 200.0, 100.0));
        let [a, b] = [x + 60.0, x + 140.0];
        objects.extend([
            line(&format!("S{i}0"), "SLOTS", [a, 40.0], [b, 40.0]),
            arc(&format!("S{i}1"), "SLOTS", [b, 50.0], 10.0, 270.0, 90.0),
            line(&format!("S{i}2"), "SLOTS", [b, 60.0], [a, 60.0]),
            arc(&format!("S{i}3"), "SLOTS", [a, 50.0], 10.0, 90.0, 270.0),
        ]);
    }
    objects
        .iter_mut()
        .filter(|o| o.layer == "SLOTS")
        .for_each(|o| o.selected = false);
    let notices = refused(&objects, &[("CUT", Role::Cut)]);
    let says = "Select it too, or move it to a layer of its own and leave that out.";
    assert!(notices[0].text.ends_with(says), "{}", notices[0].text);
}

/// Handles: P a side of a plate or the whole of it, H what is cut from it, I what is cut or drawn in
/// that, B a bend line, D a dimension, each with the plate's number; X what lies over a corner.
fn sheet(r: &mut Random) -> (Vec<Object>, String) {
    let (columns, rows) = (1 + r.below(2), 1 + r.below(2));
    let plates = r.of(&["CUT", "PLATE", "0"]);
    let holes = r.of(&["CUT", "HOLES", plates]);
    let (bends, dims) = (
        r.of(&["", "", "BEND", "K"]),
        r.of(&["", "", "DIM", "A1", "0"]),
    );
    let picks = r.of(&["all", "all", "parts", "only holes", "some"]);
    let over = r.of(&["", "circle", "two circles", "part"]);
    let inside = r.of(&["", "sink", "off", "pieces", "figure", "small"]);
    let has_forks = r.below(3) == 0;
    let mut objects: Vec<Object> = vec![];
    for i in 0..columns * rows {
        let (w, h) = (r.within(70.0, 600.0), r.within(60.0, 330.0));
        let (x, y) = (700.0 * (i % columns) as f64, 450.0 * (i / columns) as f64);
        // Most of them are whole, and then nothing is drawn in their holes: that stops by itself.
        let gap = [0.4, 3.0, 12.0, 25.0][r.below(4)];
        let is_open = r.below(3) == 0;
        let gap = if is_open {
            f64::min(gap, 0.08 * f64::min(w, h))
        } else {
            0.0
        };
        let inside = if is_open { inside } else { "" };
        let mut add = |mut o: Object| {
            o.selected = match picks {
                "parts" => "PHI".contains(&o.handle[..1]),
                "only holes" => "HI".contains(&o.handle[..1]),
                "some" => i % 2 == 0,
                _ => true,
            };
            objects.push(o);
        };
        if gap == 0.0 && r.below(2) == 0 {
            add(rect(&format!("P{i}_"), plates, [x, y], w, h));
        } else {
            sides(&format!("P{i}_"), plates, [x, y], w, h, gap)
                .into_iter()
                .for_each(&mut add);
            if has_forks && gap > 0.0 {
                let to = [x + gap + 0.1 * w, y + 0.1 * w];
                add(line(&format!("B{i}_9"), plates, [x + gap, y], to));
            }
        }
        let (e, size) = (0.22 * f64::min(w, h), 0.06 * f64::min(w, h));
        let at = [[x + e, y + e], [x + w - e, y + e], [x + w - e, y + h - e]];
        for (k, at) in at.into_iter().enumerate().take(r.below(4)) {
            add(circle(&format!("H{i}_{k}"), holes, at, size));
            let (to, by) = match inside {
                "sink" => (0.0, 0.4),
                "off" => (0.5, 0.2),
                _ => continue,
            };
            add(circle(
                &format!("I{i}_{k}"),
                holes,
                [at[0] + to * size, at[1]],
                by * size,
            ));
        }
        if ["pieces", "figure", "small"].contains(&inside) {
            let ([a, b], u, v) = ([x + 0.3 * w, y + 0.4 * h], 0.4 * w, 0.5 * h);
            add(rect(&format!("H{i}_9"), holes, [a, b], u, v));
            let inner = match inside {
                "pieces" => vec![[0.05, 0.1, 0.4, 0.8], [0.55, 0.1, 0.4, 0.8]],
                "figure" => vec![[0.3, 0.15, 0.4, 0.2], [0.3, 0.6, 0.4, 0.2]],
                _ => vec![[r.within(0.1, 0.8), r.within(0.1, 0.8), 0.07, 0.07]],
            };
            for (k, [p, q, s, t]) in inner.into_iter().enumerate() {
                add(rect(
                    &format!("I{i}_{}", 10 + k),
                    holes,
                    [a + p * u, b + q * v],
                    s * u,
                    t * v,
                ));
            }
        }
        if !bends.is_empty() {
            let at = x + r.within(0.1, 0.9) * w;
            add(line(&format!("B{i}_0"), bends, [at, y], [at, y + h]));
        }
        if !dims.is_empty() {
            for (k, (a, b)) in [
                ([x, y - 15.0], [x + w, y - 15.0]),
                ([x, y - 2.0], [x, y - 17.0]),
                ([x + w, y - 2.0], [x + w, y - 17.0]),
                ([x - 15.0, y], [x - 15.0, y + h]),
                ([x - 2.0, y], [x - 17.0, y]),
                ([x - 2.0, y + h], [x - 17.0, y + h]),
            ]
            .into_iter()
            .enumerate()
            {
                add(line(&format!("D{i}_{k}"), dims, a, b));
            }
        }
        let radius = r.within(0.1, 0.5) * f64::min(w, h);
        let mut lies_over = match over {
            "" => vec![],
            "part" => vec![rect(
                "X",
                "OTHER",
                [x + w - radius, y - 40.0],
                radius + 50.0,
                40.0 + radius,
            )],
            _ => vec![
                circle("X", "DETAIL", [x, y], radius),
                circle("X", "DETAIL", [x + w, y + h], radius),
            ],
        };
        lies_over.truncate(if over == "two circles" { 2 } else { 1 });
        for (k, mut o) in lies_over.into_iter().enumerate() {
            o.handle = format!("X{i}_{k}");
            o.selected = false;
            objects.push(o);
        }
    }
    let what = format!(
        "{columns} x {rows} plates on {plates}, holes on {holes} with {inside:?} in them, bends on {bends:?}, dimensions on {dims:?}, {over:?} over the corners, {picks} selected, forks {has_forks}"
    );
    (objects, what)
}

/// Where the panel asks, both answers that somebody might give for a plate; what it proposes stays.
#[test]
fn no_hole_becomes_a_part_without_a_word() {
    let r = &mut Random(31);
    let (mut told, mut stopped, mut right) = (0, 0, 0);
    for n in 0..700 {
        let (objects, what) = sheet(r);
        let selected = |layer: &str| objects.iter().any(|o| o.selected && o.layer == layer);
        let plates = &objects
            .iter()
            .find(|o| o.handle.starts_with('P'))
            .unwrap()
            .layer;
        for answer in [Role::Cut, Role::LeaveOut] {
            let has = |layer: &str, of: &str| {
                let mut on_it = objects.iter().filter(|o| o.layer == layer);
                on_it.any(|o| of.contains(&o.handle[..1]))
            };
            let roles = proposals(&objects).into_iter().map(|(layer, proposal)| {
                let role = match proposal.role {
                    _ if !selected(&layer) => Role::Mark,
                    Ok(role) => role,
                    Err(_) if has(&layer, "PHI") => answer,
                    Err(_) if has(&layer, "B") => Role::Mark,
                    Err(_) => Role::LeaveOut,
                };
                (layer, role)
            });
            let mut s = settings(&[]);
            (s.sheet, s.roles) = ([3000.0, 2000.0], roles.collect());
            let Ok(prepared) = prepare(&objects, &s) else {
                stopped += 1;
                continue;
            };
            let is_whole = |p: usize| prepared.members(p).any(|h| h.starts_with('P'));
            let text = &prepared.understood;
            for warning in &prepared.warnings {
                let is_selected = |h: &String| objects.iter().any(|o| o.selected && o.handle == *h);
                let is_wrong = warning.text.contains("not selected")
                    && warning.handles.iter().any(is_selected);
                assert!(!is_wrong, "{n}: {what}: {warning:?}");
            }
            if (0..prepared.parts).all(is_whole) {
                right += 1;
            } else {
                // It has to be about the plates.
                let about = format!("on layer {plates}");
                let mut sentences = text.split(". ").filter(|s| s.contains(" inside "));
                let is_told = sentences.any(|s| s.contains(&about));
                assert!(is_told, "{n}: {what}, {answer:?}: {text}");
                told += 1;
            }
        }
    }
    assert!(
        told > 30 && right > 30 && stopped > 300,
        "{told} {right} {stopped}"
    );
}
