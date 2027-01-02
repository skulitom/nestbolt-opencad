//! Where a layer's name or its lines leave two readings, the person is asked.
mod common;
use common::*;
use nest::*;

fn question(objects: &[Object], layer: &str) -> Question {
    match &proposals(objects)[layer].role {
        Ok(role) => panic!("{layer} was guessed to be {role:?}"),
        Err(question) => question.clone(),
    }
}

fn role(objects: &[Object], layer: &str) -> Role {
    match &proposals(objects)[layer].role {
        Ok(role) => *role,
        Err(question) => panic!("{layer}: {question:?}"),
    }
}

/// A plate with a closed shape on each of these layers.
fn plate_with(plate: &str, layers: &[&str]) -> Vec<Object> {
    let mut objects = vec![rect("P", plate, [0.0, 0.0], 400.0, 100.0)];
    for (i, layer) in layers.iter().enumerate() {
        let at = [20.0 + 80.0 * i as f64, 20.0];
        objects.push(rect(&format!("K{i}"), layer, at, 40.0, 30.0));
    }
    objects
}

#[test]
fn a_name_says_what_is_not_cut_through() {
    let marks = [
        "POCKET",
        "Pockets 3mm",
        "RECESS",
        "GROOVES",
        "CARVING",
        "COUNTERSINK",
        "SINKS",
        "TASCHEN",
        "Senkungen",
        "KIESZENIE",
        "POCKET HOLES",
        "V-CARVE",
        "Counterbores",
        "C-BORE",
        "Aussensenkung",
        "BEND",
        "Abkantung",
        "ETCH",
    ];
    for name in marks {
        assert_eq!(role(&plate_with("0", &[name]), name), Role::Mark, "{name}");
    }
    // Words that only sound like it: a vertical, outer edges and contours, the hole for a sink.
    let others = [
        "SENKRECHT",
        "Aussenkante",
        "AUSSENKANTEN",
        "Außenkante",
        "Aussenkontur",
        "INNENKANTE",
        "HEATSINK",
        "SCARVES",
        "SINK CUTOUT",
        "SINK_CUT_OUT",
        "SKETCH",
        "STRETCHER",
        "MANIFOLD",
        "SCAFFOLD",
    ];
    for name in others {
        assert_eq!(role(&plate_with("0", &[name]), name), Role::Cut, "{name}");
    }
}

#[test]
fn a_name_says_what_is_cut() {
    let cuts = [
        "HOLES",
        "slots",
        "CUT",
        "CUTOUTS",
        "Bores",
        "BOHRUNGEN",
        "DRILL 5",
        "OTWORY",
        "LOCH",
        "Löcher",
        "LOECHER",
        "OPENINGS",
        "SINK CUTOUT",
    ];
    for name in cuts {
        let two = plate_with("0", &[name, "K", "L"]);
        assert_eq!(role(&two, name), Role::Cut, "{name}");
        question(&two, "K");
        question(&two, "L");
    }
    // What says that it isn't cut says nothing about holes.
    question(&plate_with("0", &["UNCUT", "HOLES"]), "UNCUT");
    question(&plate_with("0", &["NO_CUT", "HOLES"]), "NO_CUT");
    question(&plate_with("0", &["BLIND HOLES", "HOLES"]), "BLIND HOLES");
    question(&plate_with("0", &["Sackloch", "HOLES"]), "Sackloch");
}

#[test]
fn holes_and_pockets_on_plain_layers_are_told_apart_by_the_person() {
    let objects = plate_with("0", &["A", "B"]);
    for (layer, handle) in [("A", "K0"), ("B", "K1")] {
        let q = question(&objects, layer);
        assert_eq!(q.reason, "Holes or pockets?");
        let says = format!(
            "Shapes on layer {layer} lie inside others. Parts or holes: choose Cut. Pockets or engravings: choose Mark."
        );
        assert_eq!(q.text, says);
        assert_eq!(q.outlines, [handle]);
    }
    // Followed, each answer gives the plate that was meant.
    let mut s = settings(&[("0", Role::Cut), ("A", Role::Cut), ("B", Role::Mark)]);
    let p = prepare(&objects, &s).unwrap_or_else(|n| panic!("{n:?}"));
    assert!(
        p.understood.starts_with("1 part, 1 hole, 1 mark."),
        "{}",
        p.understood
    );
    s.roles.remove("B");
    let notices = parts_of(&objects, &s).unwrap_err();
    assert!(
        notices[0]
            .text
            .contains("Pockets or engravings: choose Mark")
    );
    // The reviewer's pocket: its name is enough, and the holes are asked about no more than before.
    let pocket = plate_with("0", &["POCKET", "HOLES"]);
    assert_eq!(
        (role(&pocket, "POCKET"), role(&pocket, "HOLES")),
        (Role::Mark, Role::Cut)
    );
}

#[test]
fn a_plate_and_its_holes_ask_no_more_than_before() {
    // On two plain layers, alone and in a frame.
    let mut two = plate_with("OUTER", &["INNER", "INNER"]);
    assert_eq!(role(&two, "INNER"), Role::Cut);
    two.push(rect("F", "FRAME", [-50.0, -50.0], 600.0, 400.0));
    assert_eq!(role(&two, "INNER"), Role::Cut);
    // Shapes of two layers, but in different plates.
    let mut apart = plate_with("OUTER", &["INNER"]);
    apart.push(rect("Q", "OUTER", [0.0, 200.0], 100.0, 60.0));
    apart.push(circle("R", "OTHER", [50.0, 230.0], 9.0));
    assert_eq!(
        (role(&apart, "INNER"), role(&apart, "OTHER")),
        (Role::Cut, Role::Cut)
    );
    // The workshop's drawing asks what it asked before.
    let asked: Vec<String> = (proposals(&job()).into_iter())
        .filter(|(_, p)| p.role.is_err())
        .map(|(l, _)| l)
        .collect();
    assert_eq!(asked, ["BEND", "FRAME", "OUTLINE"]);
}

/// Four lines of a plate of 200 x 100 with this much missing at each corner, by `keep`.
fn gapped(gap: f64, keep: &[usize]) -> Vec<Object> {
    let (w, h) = (200.0, 100.0);
    let ends = [
        ([gap, 0.0], [w - gap, 0.0]),
        ([w, gap], [w, h - gap]),
        ([w - gap, h], [gap, h]),
        ([0.0, h - gap], [0.0, gap]),
    ];
    let side = |&i: &usize| line(&format!("L{i}"), "PLATE", ends[i].0, ends[i].1);
    keep.iter().map(side).collect()
}

fn holes(at: &[P]) -> Vec<Object> {
    let hole = |(i, at): (usize, &P)| circle(&format!("H{i}"), "HOLES", *at, 6.0);
    at.iter().enumerate().map(hole).collect()
}

#[test]
fn an_outline_that_does_not_close_is_asked_about() {
    let everywhere = [[30.0, 30.0], [170.0, 30.0], [100.0, 85.0]];
    let shapes = [
        gapped(10.0, &[0, 1, 2, 3]),
        gapped(14.0, &[0, 1, 2, 3]),
        // Long gaps, one side missing, whole or with its corners gone.
        gapped(28.0, &[0, 1, 2, 3]),
        gapped(0.0, &[0, 1, 3]),
        gapped(0.0, &[0, 1, 2]),
        gapped(10.0, &[0, 1, 3]),
        gapped(10.0, &[1, 2, 3]),
    ];
    for (n, lines) in shapes.iter().enumerate() {
        // Wherever the holes are, alone and together, but for one alone that reaches over the
        // straight line from end to end.
        for (m, at) in [
            &everywhere[..],
            &everywhere[..1],
            &everywhere[1..2],
            &everywhere[2..],
            &[[12.0, 88.0]],
        ]
        .into_iter()
        .enumerate()
        {
            if (n, m) == (5, 3) || (n > 0 && m == 4) {
                continue;
            }
            let objects = [&lines[..], &holes(at)].concat();
            let q = question(&objects, "PLATE");
            let (others, outlines) = match at.len() {
                1 => ("1 other", "1 outline"),
                _ if n == 5 => ("2 others", "2 outlines"),
                _ => ("3 others", "3 outlines"),
            };
            assert_eq!(
                q.reason,
                format!("Goes round {others} but isn't closed."),
                "{n}"
            );
            let says = format!(
                "Lines on layer PLATE go round {outlines} but don't meet. A plate: close its corners. Dimensions or the drawing's frame: choose Leave out."
            );
            assert_eq!(q.text, says);
            assert_eq!(q.outlines.len(), lines.len());
            assert_eq!(proposals(&objects)["PLATE"].outlines.len(), lines.len());
        }
    }
    // Holes in the middle of round corners that are gone, large ones too.
    let at = [[14.0, 14.0], [186.0, 14.0], [186.0, 86.0], [14.0, 86.0]];
    for radius in [2.0, 6.0, 9.0] {
        for keep in [&[0, 1, 2, 3][..], &[0, 1, 3]] {
            let hole = |(i, at): (usize, &P)| circle(&format!("H{i}"), "HOLES", *at, radius);
            let holes: Vec<Object> = at.iter().enumerate().map(hole).collect();
            let q = question(&[gapped(14.0, keep), holes].concat(), "PLATE");
            assert!(
                q.reason.starts_with("Goes round "),
                "{radius}: {}",
                q.reason
            );
        }
    }
    // Two plates beside each other, each with a hole.
    let mut two = [gapped(14.0, &[0, 1, 2, 3]), holes(&everywhere[..1])].concat();
    for mut o in two.clone() {
        o.handle += "x";
        o.geometry = transform(&o.geometry, 0.0, [230.0, 0.0]).unwrap();
        two.push(o);
    }
    let q = question(&two, "PLATE");
    assert_eq!(
        (q.reason.as_str(), q.outlines.len()),
        ("Goes round 2 others but isn't closed.", 8)
    );
    // A frame round plates, its corners missing.
    let c = [[0.0, 0.0], [420.0, 297.0]];
    let mut frame = vec![
        line("F0", "FRAME", [15.0, 0.0], [405.0, 0.0]),
        line("F1", "FRAME", [420.0, 15.0], [420.0, 282.0]),
        line("F2", "FRAME", [405.0, c[1][1]], [15.0, c[1][1]]),
        line("F3", "FRAME", [0.0, 282.0], [0.0, 15.0]),
    ];
    for i in 0..4 {
        let x = 20.0 + 95.0 * f64::from(i);
        frame.push(rect(&format!("P{i}"), "CUT", [x, 60.0], 80.0, 100.0));
    }
    assert_eq!(
        question(&frame, "FRAME").reason,
        "Goes round 4 others but isn't closed."
    );
    // With its title on the layer too, and no part of the drawing.
    frame.push(rect("T", "FRAME", [300.0, 5.0], 100.0, 30.0));
    let says = "Lines on layer FRAME go round 4 outlines but don't meet. A plate: close its corners. Only dimensions or the drawing's frame: choose Leave out.";
    assert_eq!(question(&frame, "FRAME").text, says);
}

#[test]
fn lines_that_only_lie_about_are_marks() {
    let plate = [
        rect("P", "CUT", [0.0, 0.0], 200.0, 100.0),
        circle("H0", "HOLES", [15.0, 15.0], 6.0),
        circle("H1", "HOLES", [170.0, 80.0], 6.0),
    ];
    // Dimensions on two sides with their ticks, below and left, below and above.
    let dimension = |n: &str, a: P, b: P, tick: P| {
        let ends = |p: P| {
            (
                [p[0] - tick[0], p[1] - tick[1]],
                [p[0] + tick[0], p[1] + tick[1]],
            )
        };
        vec![
            line(&format!("{n}0"), "DIM", a, b),
            line(&format!("{n}1"), "DIM", ends(a).0, ends(a).1),
            line(&format!("{n}2"), "DIM", ends(b).0, ends(b).1),
        ]
    };
    let below = dimension("U", [0.0, -20.0], [200.0, -20.0], [0.0, 18.0]);
    let above = dimension("O", [0.0, 120.0], [200.0, 120.0], [0.0, 18.0]);
    let left = dimension("L", [-20.0, 0.0], [-20.0, 100.0], [18.0, 0.0]);
    // Centre lines through a hole, a bend line, a title beside the part.
    let centre = |layer: &str, [x, y]: P, by: f64| {
        vec![
            line(&format!("X{x}"), layer, [x - by, y], [x + by, y]),
            line(&format!("Y{x}"), layer, [x, y - by], [x, y + by]),
        ]
    };
    let title = vec![
        line("T0", "TITLE", [230.0, 0.0], [330.0, 0.0]),
        line("T1", "TITLE", [230.0, 10.0], [330.0, 10.0]),
        line("T2", "TITLE", [280.0, 0.0], [280.0, 40.0]),
    ];
    let bend = vec![
        line("B", "K", [60.0, 0.0], [60.0, 100.0]),
        line("C", "K", [140.0, 0.0], [140.0, 100.0]),
    ];
    // A title block, a list of parts and the marks at the middle of the sheet's sides.
    let sheet = vec![
        line("S0", "SHEET", [230.0, -80.0], [330.0, -80.0]),
        line("S1", "SHEET", [230.0, -60.0], [330.0, -60.0]),
        line("S2", "SHEET", [280.0, -80.0], [280.0, -60.0]),
        line("S3", "SHEET", [-120.0, 160.0], [-60.0, 160.0]),
        line("S4", "SHEET", [-120.0, 180.0], [-60.0, 180.0]),
        line("S5", "SHEET", [100.0, 180.0], [100.0, 200.0]),
        line("S6", "SHEET", [-130.0, 50.0], [-110.0, 50.0]),
        line("S7", "SHEET", [340.0, 30.0], [340.0, 70.0]),
        line("S8", "SHEET", [100.0, -120.0], [100.0, -100.0]),
    ];
    let cases = [
        ("SHEET", sheet),
        ("DIM", [below.clone(), left.clone()].concat()),
        ("DIM", [below.clone(), above].concat()),
        (
            "AXIS",
            [
                centre("AXIS", [15.0, 15.0], 10.0),
                centre("AXIS", [170.0, 80.0], 300.0),
            ]
            .concat(),
        ),
        ("TITLE", title),
        ("K", bend),
    ];
    for (layer, lines) in &cases {
        let objects = [&plate[..], lines].concat();
        assert_eq!(role(&objects, layer), Role::Mark, "{layer}");
        // Nor do they stop the nest, selected or not, where they lie outside the part.
        if ["DIM", "TITLE", "SHEET"].contains(layer) {
            let s = settings(&[
                ("CUT", Role::Cut),
                ("HOLES", Role::Cut),
                (layer, Role::Mark),
            ]);
            assert_eq!(parts_of(&objects, &s).unwrap(), ["P H0 H1"]);
            let mut open = objects.clone();
            open[3..].iter_mut().for_each(|o| o.selected = false);
            assert_eq!(parts_of(&open, &s).unwrap(), ["P H0 H1"]);
        }
    }
    // A row of plates, each with dimensions below and left of it.
    let mut row = vec![];
    for i in 0..4 {
        for mut o in [&plate[..], &below, &left].concat() {
            o.handle = format!("{}/{i}", o.handle);
            o.geometry = transform(&o.geometry, 0.0, [250.0 * f64::from(i), 0.0]).unwrap();
            row.push(o);
        }
    }
    assert_eq!(role(&row, "DIM"), Role::Mark);
}

#[test]
fn holes_do_not_leave_a_plate_that_does_not_close() {
    let at = [[30.0, 30.0], [170.0, 30.0]];
    for lines in [
        gapped(14.0, &[0, 1, 2, 3]),
        gapped(10.0, &[0, 1, 3]),
        gapped(28.0, &[0, 1, 2, 3]),
    ] {
        let mut objects = [&lines[..], &holes(&at)].concat();
        for selected in [true, false] {
            objects[..lines.len()]
                .iter_mut()
                .for_each(|o| o.selected = selected);
            let s = settings(&[("PLATE", Role::Mark), ("HOLES", Role::Cut)]);
            if selected {
                let notices = parts_of(&objects, &s).expect_err("loose holes");
                let says = "2 parts lie inside lines on layer PLATE that don't meet. A plate: close its corners and set PLATE to Cut. Dimensions or the drawing's frame: set PLATE to Leave out.";
                assert_eq!((notices.len(), notices[0].text.as_str()), (1, says));
                assert_eq!(notices[0].handles.len(), lines.len());
            } else {
                // They may be anything of the plates beside, so it is said and doesn't stop.
                let p = prepare(&objects, &s).unwrap_or_else(|n| panic!("{n:?}"));
                let says = "2 parts lie inside lines on layer PLATE that are not selected. If they are holes, select those lines too.";
                assert!(p.understood.ends_with(says), "{}", p.understood);
                assert_eq!(p.warnings[0].handles.len(), lines.len());
            }
            // Left out by the person it may stay, and that is said.
            let s = settings(&[("PLATE", Role::LeaveOut), ("HOLES", Role::Cut)]);
            let p = prepare(&objects, &s).unwrap_or_else(|n| panic!("{n:?}"));
            let says = "2 parts lie inside lines on layer PLATE that are left out.";
            assert!(p.understood.ends_with(says), "{}", p.understood);
        }
    }
    // The advice, followed: the corners closed, and the layer cut.
    let mut closed = [gapped(0.0, &[0, 1, 2, 3]), holes(&at)].concat();
    let s = settings(&[("PLATE", Role::Cut), ("HOLES", Role::Cut)]);
    assert_eq!(parts_of(&closed, &s).unwrap(), ["L0 L1 L2 L3 H0 H1"]);
    // A left-out layer with such a frame and plates on it is not left out as a whole.
    closed.iter_mut().for_each(|o| {
        o.layer = if o.handle.starts_with('L') {
            "0"
        } else {
            "HOLES"
        }
        .into()
    });
    closed.extend([
        line("F0", "0", [-30.0, -50.0], [230.0, -50.0]),
        line("F1", "0", [250.0, -30.0], [250.0, 130.0]),
        line("F2", "0", [230.0, 150.0], [-30.0, 150.0]),
        line("F3", "0", [-50.0, 130.0], [-50.0, -30.0]),
    ]);
    let s = settings(&[("0", Role::LeaveOut), ("HOLES", Role::Cut)]);
    let notices = parts_of(&closed, &s).expect_err("loose holes");
    assert!(
        notices[0]
            .text
            .contains("Layer 0 holds the frame and also 1 outline of your parts"),
        "{notices:?}"
    );
}

#[test]
fn open_lines_round_holes_are_never_called_a_mark() {
    let at = [[30.0, 30.0], [170.0, 30.0]];
    let all = [("PLATE", Role::Cut), ("HOLES", Role::Cut)];
    for keep in [&[0, 1, 2, 3][..], &[0, 1, 3]] {
        let lines = gapped(14.0, keep);
        let objects = [&lines[..], &holes(&at)].concat();
        let notices = parts_of(&objects, &settings(&all)).expect_err("open lines");
        let says = "Lines on layer PLATE go round 2 outlines but don't meet. A plate: close its corners. Dimensions or the drawing's frame: set PLATE to Leave out.";
        assert_eq!((notices.len(), notices[0].text.as_str()), (1, says));
        assert_eq!(notices[0].handles.len(), lines.len());
        // With the holes on the same layer that one can't be left out whole.
        let mut one = objects.clone();
        one.iter_mut().for_each(|o| o.layer = "PLATE".into());
        let notices = parts_of(&one, &settings(&all)).expect_err("open lines");
        assert_eq!(role(&one, "PLATE"), Role::Cut);
        let says = "Lines on layer PLATE go round 2 outlines but don't meet. A plate: close its corners. Dimensions or the drawing's frame: move it to a layer of its own and leave that out.";
        assert_eq!((notices.len(), notices[0].text.as_str()), (1, says));
    }
    // A bend line on a layer that is cut is still one.
    let bent = [
        rect("P", "PLATE", [0.0, 0.0], 200.0, 100.0),
        line("B", "BENT", [60.0, 0.0], [60.0, 100.0]),
    ];
    let s = settings(&[("PLATE", Role::Cut), ("BENT", Role::Cut)]);
    let notices = parts_of(&bent, &s).expect_err("an open line");
    assert!(
        notices[0]
            .text
            .contains("A bend line or mark: set BENT to Mark."),
        "{notices:?}"
    );
}

/// The same drawing turned by any angle and drawn in any unit is understood in the same way.
#[test]
fn neither_turning_nor_size_changes_what_goes_round() {
    let at = [[30.0, 30.0], [170.0, 30.0]];
    let dimension = [
        line("D0", "DIM", [0.0, -20.0], [200.0, -20.0]),
        line("D1", "DIM", [-20.0, 0.0], [-20.0, 100.0]),
        line("D2", "DIM", [0.0, -3.0], [0.0, -22.0]),
        line("D3", "DIM", [200.0, -3.0], [200.0, -22.0]),
        line("D4", "DIM", [-3.0, 0.0], [-22.0, 0.0]),
        line("D5", "DIM", [-3.0, 100.0], [-22.0, 100.0]),
    ];
    let open = [gapped(14.0, &[0, 1, 2, 3]), holes(&at)].concat();
    let whole = [rect("P", "CUT", [0.0, 0.0], 200.0, 100.0)];
    // Plates in rows and columns, each with its own dimensions below and to the left.
    let mut grid = vec![];
    for (i, j) in (0..3).flat_map(|i| (0..3).map(move |j| (i, j))) {
        for mut o in [&whole[..], &dimension].concat() {
            o.handle = format!("{}/{i}{j}", o.handle);
            let by = [250.0 * f64::from(i), 160.0 * f64::from(j)];
            o.geometry = transform(&o.geometry, 0.0, by).unwrap();
            grid.push(o);
        }
    }
    // Seen from the one at the corner, the dimensions of a whole group are two sides too.
    let mut group: Vec<Object> = grid.iter().filter(|o| o.layer == "CUT").cloned().collect();
    let two_sides = [
        ([0.0, -30.0], [700.0, -30.0]),
        ([-30.0, 0.0], [-30.0, 420.0]),
        ([0.0, -3.0], [0.0, -34.0]),
        ([700.0, -3.0], [700.0, -34.0]),
        ([-3.0, 0.0], [-34.0, 0.0]),
        ([-3.0, 420.0], [-34.0, 420.0]),
    ];
    for (i, (a, b)) in two_sides.into_iter().enumerate() {
        group.push(line(&format!("G{i}"), "A1", a, b));
    }
    for step in 0..24 {
        let turned = |objects: &[Object], by: f64| -> Vec<Object> {
            let turn = |o: &Object| Object {
                geometry: scaled(
                    &transform(&o.geometry, 15.0 * f64::from(step), [7.0, -3.0]).unwrap(),
                    by,
                ),
                ..o.clone()
            };
            objects.iter().map(turn).collect()
        };
        for by in [1.0, 1.0 / 25.4, 1000.0] {
            let q = question(&turned(&open, by), "PLATE");
            assert_eq!(
                q.reason, "Goes round 2 others but isn't closed.",
                "{step} {by}"
            );
            assert_eq!(role(&turned(&grid, by), "DIM"), Role::Mark, "{step} {by}");
            assert_eq!(role(&turned(&group, by), "A1"), Role::Mark, "{step} {by}");
        }
        let s = settings(&[("CUT", Role::Cut), ("DIM", Role::Mark)]);
        assert_eq!(
            parts_of(&turned(&grid, 1.0), &s).unwrap().len(),
            9,
            "{step}"
        );
    }
}

fn scaled(g: &Geometry, by: f64) -> Geometry {
    let p = |p: P| p.map(|v| v * by);
    match g.clone() {
        Geometry::Line { start, end } => Geometry::Line {
            start: p(start),
            end: p(end),
        },
        Geometry::Circle { center, radius } => Geometry::Circle {
            center: p(center),
            radius: radius * by,
        },
        Geometry::Polyline { vertices, closed } => Geometry::Polyline {
            vertices: vertices
                .iter()
                .map(|v| [v[0] * by, v[1] * by, v[2], v[3], v[4]])
                .collect(),
            closed,
        },
        _ => unreachable!("not in these drawings"),
    }
}

#[test]
fn holes_on_the_plates_own_layer_make_another_one_doubtful() {
    let objects = [
        rect("P", "0", [0.0, 0.0], 400.0, 200.0),
        circle("H0", "0", [20.0, 20.0], 5.0),
        circle("H1", "0", [380.0, 180.0], 5.0),
        rect("K", "A", [100.0, 40.0], 200.0, 120.0),
        rect("S", "0", [450.0, 0.0], 80.0, 60.0),
    ];
    let q = question(&objects, "A");
    assert_eq!(
        (q.reason.as_str(), q.outlines),
        ("Holes or pockets?", vec!["K".to_owned()])
    );
    assert_eq!(question(&objects, "0").reason, "Goes round 1 other.");
    // Without them it is the only layer in the plate, and with a name it is known.
    let without = [objects[0].clone(), objects[3].clone(), objects[4].clone()];
    assert_eq!(role(&without, "A"), Role::Cut);
    let mut named = objects;
    named[3].layer = "HOLES".into();
    assert_eq!(role(&named, "HOLES"), Role::Cut);
}

#[test]
fn cuts_that_do_not_go_through_are_asked_about() {
    for name in [
        "KISS CUT",
        "Kiss-cut",
        "KISSCUT",
        "V-CUT",
        "VCUT",
        "HALF CUT",
        "PARTIAL CUT",
        "OTWORY NIEPRZELOTOWE",
        "OTWÓR NIEPRZELOT.",
    ] {
        question(&plate_with("0", &[name, "HOLES"]), name);
    }
    assert_eq!(
        role(&plate_with("0", &["C'BORE", "HOLES"]), "C'BORE"),
        Role::Mark
    );
    assert_eq!(role(&plate_with("0", &["C’BORE"]), "C’BORE"), Role::Mark);
}

#[test]
fn a_piece_called_pocket_is_a_piece() {
    let bag = [
        rect("P", "CUT", [0.0, 0.0], 200.0, 150.0),
        rect("A", "POCKET", [240.0, 0.0], 90.0, 80.0),
        rect("B", "POCKET", [240.0, 100.0], 90.0, 40.0),
    ];
    assert_eq!(role(&bag, "POCKET"), Role::Cut);
    let mut s = settings(&[]);
    s.roles = guess_roles(&bag);
    assert_eq!(parts_of(&bag, &s).unwrap(), ["P", "A", "B"]);
    // One of them on the front, and they are what the name says again.
    let on_it = [
        bag[0].clone(),
        bag[1].clone(),
        rect("B", "POCKET", [20.0, 20.0], 90.0, 40.0),
    ];
    assert_eq!(role(&on_it, "POCKET"), Role::Mark);
    // What was a mark before stays one wherever it lies.
    assert_eq!(
        role(
            &[bag[0].clone(), rect("E", "ETCH", [240.0, 0.0], 9.0, 9.0)],
            "ETCH"
        ),
        Role::Mark
    );
}

/// The dimensions of a plate's hole below and to the left, their lines close enough to each other
/// to make fields, all of them outside the plates.
#[test]
fn only_what_lies_in_a_part_is_said_to() {
    let mut objects = vec![rect("F", "FRAME", [-60.0, -60.0], 600.0, 420.0)];
    for i in 0..6 {
        let [x, y] = [170.0 * f64::from(i % 3), 130.0 * f64::from(i / 3)];
        objects.push(rect(&format!("P{i}"), "CUT", [x, y], 120.0, 80.0));
        objects.push(circle(&format!("H{i}"), "CUT", [x + 40.0, y + 30.0], 6.0));
        let lines = [
            ([x, y - 18.0], [x + 40.0, y - 18.0]),
            ([x, y - 3.0], [x, y - 22.0]),
            ([x + 40.0, y - 3.0], [x + 40.0, y - 22.0]),
            ([x - 18.0, y], [x - 18.0, y + 30.0]),
            ([x - 3.0, y], [x - 22.0, y]),
            ([x - 3.0, y + 30.0], [x - 22.0, y + 30.0]),
        ];
        for (k, (a, b)) in lines.into_iter().enumerate() {
            objects.push(line(&format!("D{i}{k}"), "DIM", a, b));
        }
    }
    // Whether the name says that they are dimensions or not.
    for dims in ["DIM", "A1"] {
        let mut objects = objects.clone();
        for o in objects.iter_mut().filter(|o| o.layer == "DIM") {
            o.layer = dims.into();
        }
        let s = settings(&[
            ("CUT", Role::Cut),
            ("FRAME", Role::LeaveOut),
            (dims, Role::LeaveOut),
        ]);
        let said = |objects: &[Object]| {
            let prepared = prepare(objects, &s).unwrap_or_else(|n| panic!("{n:?}"));
            assert_eq!(prepared.parts, 6);
            prepared.understood
        };
        assert!(
            !said(&objects).contains("inside your parts"),
            "{}",
            said(&objects)
        );
        // One that does lie there is still told.
        objects.push(circle("X", dims, [100.0, 20.0], 3.0));
        assert!(
            said(&objects).ends_with(&format!(
                "1 outline inside your parts is left out (layer {dims})."
            )),
            "{}",
            said(&objects)
        );
    }
}

/// Loose lines are no frame that must lie on a layer of its own: with a small circle of theirs on a
/// part they may be left out all the same, and both are said.
#[test]
fn dimensions_with_a_circle_on_a_part_may_be_left_out() {
    let mut objects = vec![circle("X", "A1", [30.0, 30.0], 3.0)];
    for i in 0..9 {
        let [x, y] = [150.0 * f64::from(i % 3), 110.0 * f64::from(i / 3)];
        objects.push(rect(&format!("P{i}"), "CUT", [x, y], 120.0, 80.0));
        objects.push(line(
            &format!("B{i}"),
            "A1",
            [x, y - 12.0],
            [x + 120.0, y - 12.0],
        ));
        objects.push(line(
            &format!("L{i}"),
            "A1",
            [x - 12.0, y],
            [x - 12.0, y + 80.0],
        ));
    }
    let s = |role| settings(&[("CUT", Role::Cut), ("A1", role)]);
    let notices = parts_of(&objects, &s(Role::Mark)).unwrap_err();
    assert!(
        notices[0].text.ends_with(
            "Dimensions or the drawing's frame: move it to a layer of its own and leave that out."
        ),
        "{notices:?}"
    );
    let prepared = prepare(&objects, &s(Role::LeaveOut)).unwrap_or_else(|n| panic!("{n:?}"));
    let says = "4 parts lie inside lines on layer A1 that are left out. 1 outline inside your parts is left out (layer A1).";
    assert!(
        prepared.understood.ends_with(says),
        "{}",
        prepared.understood
    );
}
