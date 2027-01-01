//! What a reviewer found by hand: holes that became parts, and marks that changed their part.
mod common;
use common::*;
use nest::*;

const CUT: (&str, Role) = ("CUT", Role::Cut);
const MARK: (&str, Role) = ("MARK", Role::Mark);

fn refused(objects: &[Object], s: &Settings) -> Notice {
    let notices = parts_of(objects, s).expect_err("a refusal");
    assert_eq!(notices.len(), 1, "{notices:#?}");
    notices[0].clone()
}

fn plate() -> Object {
    rect("1", "CUT", [0.0, 0.0], 100.0, 60.0)
}

#[test]
fn a_plate_on_a_map_keeps_its_hole() {
    let mut s = settings(&[CUT]);
    (s.unit_mm, s.sheet, s.gap, s.margin, s.copies) = (1000.0, [1.0, 0.5], 0.002, 0.005, 2);
    let drawn = |x: f64, y: f64| {
        let hole = circle("2", "CUT", [x + 0.03, y + 0.03], 0.01);
        [rect("1", "CUT", [x, y], 0.1, 0.06), hole]
    };
    // One place in five lost the hole.
    for i in 0..200 {
        let (x, y) = (
            3_405_913.061 + 0.137 * f64::from(i),
            5_980_096.546 - 0.211 * f64::from(i),
        );
        assert_eq!(parts_of(&drawn(x, y), &s).unwrap(), ["1 2"], "{x} {y}");
    }
    let objects = drawn(3_405_913.061, 5_980_096.546);
    let (prepared, layout) = run(&objects, &s);
    assert_eq!(prepared.parts, 1);
    assert_eq!(layout.copies.len(), 2);
}

#[test]
fn an_object_on_a_nest_layer_inside_a_part_stops_the_nest() {
    let s = settings(&[CUT]);
    let things = [
        circle("2F4", "NEST_HOLES", [30.0, 30.0], 8.0),
        text("2F4", "nest_text", [30.0, 30.0]),
        line("2F4", "NEST_BEND", [50.0, 0.0], [50.0, 60.0]),
        object(
            "2F4",
            "NEST_X",
            unsupported("block", Some([9.0, 9.0, 20.0, 20.0]), true),
        ),
    ];
    for thing in things {
        for thing in [thing.clone(), unselected(thing)] {
            let layer = thing.layer.clone();
            let n = refused(&[plate(), thing], &s);
            assert_eq!(n.handles, ["2F4"]);
            assert!(
                n.text.starts_with("Part 1") && n.text.contains(&layer),
                "{n:?}"
            );
        }
    }
    // The sheet of an earlier nest round the part.
    let sheet = unselected(rect("A1", "NEST_SHEET", [-50.0, -50.0], 300.0, 200.0));
    let n = refused(&[plate(), sheet], &s);
    assert_eq!(n.handles, ["A1"]);
}

#[test]
fn nothing_is_nested_over_a_mark_in_an_opening() {
    let frame = [
        rect("1", "CUT", [0.0, 0.0], 100.0, 100.0),
        rect("2", "CUT", [10.0, 10.0], 80.0, 80.0),
        rect("3", "CUT", [200.0, 0.0], 60.0, 60.0),
    ];
    let mut s = settings(&[CUT, MARK]);
    s.sheet = [112.0, 112.0];
    let sheets = |more: &[Object]| {
        let objects = [&frame[..], more].concat();
        let (_, layout) = run(&objects, &s);
        layout.sheets
    };
    assert_eq!(sheets(&[]), 1);
    assert_eq!(sheets(&[text("4", "MARK", [40.0, 50.0])]), 2);
    // A scoring line across the opening, and a name that only reaches into it.
    assert_eq!(sheets(&[line("4", "MARK", [0.0, 50.0], [100.0, 50.0])]), 2);
    let mut name = text("4", "MARK", [5.0, 50.0]);
    name.extent = Some([5.0, 50.0, 30.0, 53.0]);
    assert_eq!(sheets(&[name]), 2);
    // Lines of a paragraph that reach into it away from the diagonal of their box, or all over it.
    let mut lines = text("4", "MARK", [2.0, 98.0]);
    for extent in [
        [2.0, 5.0, 98.0, 98.0],
        [2.0, 70.0, 98.0, 99.0],
        [40.0, 2.0, 98.0, 30.0],
    ] {
        lines.extent = Some(extent);
        assert_eq!(sheets(&[lines.clone()]), 2, "{extent:?}");
    }
    let mut small = frame.clone();
    small[1] = rect("2", "CUT", [60.0, 8.0], 35.0, 10.0);
    small[2] = rect("3", "CUT", [200.0, 0.0], 25.0, 4.0);
    s.sheet = [112.0, 112.0];
    s.gap = 0.5;
    let sheets = |extent: Option<[f64; 4]>| {
        let mut name = text("4", "MARK", [5.0, 30.0]);
        name.extent = extent;
        let objects = [&small[..], &[name]].concat();
        run(&objects, &s).1.sheets
    };
    assert_eq!(sheets(None), 1);
    assert_eq!(sheets(Some([5.0, 10.0, 95.0, 30.0])), 2);
    s = settings(&[CUT, MARK]);
    s.sheet = [112.0, 112.0];
    let sheets = |more: &[Object]| run(&[&frame[..], more].concat(), &s).1.sheets;
    // Beside the opening it does no harm.
    assert_eq!(sheets(&[line("4", "MARK", [0.0, 5.0], [100.0, 5.0])]), 1);
}

/// A plate of four lines, one of them `gap` too short, with two holes on a layer of their own.
fn gapped(gap: f64, layer: &str) -> Vec<Object> {
    vec![
        line("1", layer, [0.0, 0.0], [100.0, 0.0]),
        line("2", layer, [100.0, 0.0], [100.0, 60.0]),
        line("3", layer, [100.0, 60.0], [0.0, 60.0]),
        line("4", layer, [0.0, 60.0], [0.0, gap]),
        circle("5", "HOLES", [30.0, 30.0], 8.0),
        circle("6", "HOLES", [70.0, 30.0], 8.0),
    ]
}

#[test]
fn an_outline_with_a_gap_does_not_let_its_holes_go() {
    for gap in [0.006, 0.2, 1.0, 20.0] {
        let objects = gapped(gap, "PLATE");
        let mut s = settings(&[]);
        s.roles = guess_roles(&objects);
        // Its plate or a frame: the person says which.
        assert!(!s.roles.contains_key("PLATE"), "{gap}");
        assert!(refused(&objects, &s).text.contains("PLATE"));
        s.roles.insert("PLATE".into(), Role::Cut);
        let n = refused(&objects, &s);
        assert_eq!(n.handles, ["1", "4"]);
        assert!(
            n.text.contains("PLATE") && !n.text.contains("Mark"),
            "{n:?}"
        );
        // Somebody sets it to Mark all the same, or forgets to select it.
        s.roles.insert("PLATE".into(), Role::Mark);
        assert_eq!(refused(&objects, &s).handles, ["1", "2", "3", "4"]);
        let mut open = objects.clone();
        open[..4].iter_mut().for_each(|o| o.selected = false);
        assert_eq!(refused(&open, &s).handles, ["1", "2", "3", "4"]);
        s.roles.remove("PLATE");
        assert_eq!(refused(&open, &s).handles, ["1", "2", "3", "4"]);
        // Only by hand.
        s.roles.insert("PLATE".into(), Role::LeaveOut);
        let prepared = prepare(&objects, &s).unwrap_or_else(|n| panic!("{n:?}"));
        let says = if gap > 0.1 {
            "2 parts lie inside line 1, line 2 and 2 more on layer PLATE, which are left out."
        } else {
            "2 parts lie inside an outline on layer PLATE that is left out."
        };
        assert_eq!(prepared.warnings[0].text, says);
    }
}

#[test]
fn whatever_lies_round_a_part_is_asked_about() {
    let s = settings(&[CUT, MARK]);
    let round = |layer: &str| {
        let shapes = [
            circle("9", layer, [50.0, 30.0], 90.0).geometry,
            rect("9", layer, [-9.0, -9.0], 200.0, 200.0).geometry,
            // Three sides of an oblong.
            polyline(
                "9",
                layer,
                &[[-9.0, -9.0], [150.0, -9.0], [150.0, 99.0], [-9.0, 99.0]],
                false,
            )
            .geometry,
        ];
        shapes.map(|g| object("9", layer, g))
    };
    for layer in ["CUT", "MARK", "OTHER"] {
        for shape in round(layer) {
            let n = refused(&[plate(), unselected(shape)], &s);
            assert_eq!(n.handles, ["9"]);
            assert!(n.text.contains(&format!("layer {layer}")), "{n:?}");
        }
    }
    // A table drawn as a grid, with the plate in one of its cells.
    let mut grid = vec![plate()];
    let c = [-50.0, 150.0, 250.0];
    for i in 0..3 {
        for k in 0..2 {
            let (across, up) = (
                [[c[k], c[i]], [c[k + 1], c[i]]],
                [[c[i], c[k]], [c[i], c[k + 1]]],
            );
            grid.push(unselected(line(
                &format!("H{i}{k}"),
                "GRID",
                across[0],
                across[1],
            )));
            grid.push(unselected(line(&format!("V{i}{k}"), "GRID", up[0], up[1])));
        }
    }
    refused(&grid, &s);
    // What only lies beside it, or is open to the side, is not round it.
    let corner = [[-9.0, 99.0], [-9.0, -9.0], [150.0, -9.0]];
    let beside = [
        plate(),
        unselected(polyline("9", "OTHER", &corner, false)),
        unselected(circle("8", "OTHER", [200.0, 0.0], 50.0)),
    ];
    assert_eq!(parts_of(&beside, &s).unwrap(), ["1"]);
}

#[test]
fn a_text_that_leaves_its_part_is_mentioned() {
    // As the program draws it: the anchor may be anywhere in it.
    let long = |at: P, rotation_deg: f64, extent: Option<[f64; 4]>| {
        let geometry = Geometry::Text {
            at,
            to: None,
            height: 8.0,
            rotation_deg,
            value: "P-12345678".into(),
        };
        let mut o = object("2", "MARK", geometry);
        o.extent = extent;
        o
    };
    let warnings = |o: Object| {
        let prepared = prepare(&[plate(), o], &settings(&[CUT, MARK]));
        prepared.unwrap_or_else(|n| panic!("{n:?}")).warnings
    };
    let found = warnings(long([60.0, 30.0], 0.0, Some([60.0, 30.0, 124.0, 38.0])));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].handles, ["2"]);
    assert_eq!(found[0].text, "Text 2 on layer MARK runs out of part 1.");
    // Centred, right-aligned, and slanting from edge to edge without a corner of its letters outside.
    assert_eq!(
        warnings(long([50.0, 30.0], 0.0, Some([18.0, 26.0, 82.0, 34.0]))),
        []
    );
    assert_eq!(
        warnings(long([99.0, 30.0], 0.0, Some([35.0, 26.0, 99.0, 34.0]))),
        []
    );
    assert_eq!(
        warnings(long([10.0, 55.0], 315.0, Some([5.0, 5.0, 55.0, 55.0]))),
        []
    );
    // Its end inside and its beginning beside the part.
    assert_eq!(
        warnings(long([20.0, 30.0], 0.0, Some([-44.0, 26.0, 20.0, 34.0]))).len(),
        1
    );
    // Where nobody knows, nothing is said.
    assert_eq!(warnings(long([60.0, 30.0], 0.0, None)), []);
    // One that is anchored beside the part and reaches into it, selected or not.
    let beside = long([-20.0, 30.0], 0.0, Some([-20.0, 26.0, 44.0, 34.0]));
    for o in [beside.clone(), unselected(beside)] {
        let found = warnings(o);
        assert!(
            found.len() == 1 && found[0].text.contains("part 1"),
            "{found:?}"
        );
    }
}

/// A hole on a layer whose name is empty, as some exporters write it.
#[test]
fn a_layer_without_a_name_is_a_layer() {
    let objects = [
        rect("P", "CUT", [0.0, 0.0], 400.0, 300.0),
        circle("H", "", [100.0, 100.0], 20.0),
        circle("I", "", [300.0, 200.0], 20.0),
    ];
    let found = proposals(&objects);
    assert_eq!(found[""].role, Ok(Role::Cut));
    assert_eq!(
        found["CUT"].role.as_ref().unwrap_err().reason,
        "Goes round 2 others."
    );
    let s = settings(&[("CUT", Role::Cut), ("", Role::Cut)]);
    assert_eq!(parts_of(&objects, &s).unwrap(), ["P H I"]);
    // The plate on it too, with a hole of another layer: it is asked about as well.
    let turned = objects.map(|o| Object {
        layer: if o.layer.is_empty() { "HOLES" } else { "" }.into(),
        ..o
    });
    assert!(proposals(&turned)[""].role.is_err()); // And a text has a word for it.
    let notices = parts_of(&turned, &settings(&[("HOLES", Role::Cut)])).unwrap_err();
    let says = "The outline on layer (no name) goes round 2 others.";
    assert!(notices[0].text.starts_with(says), "{}", notices[0].text);
}
