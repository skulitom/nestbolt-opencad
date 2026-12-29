//! The table of drawings: each with the answer that a workshop expects.
mod common;
use common::*;
use nest::*;

const CUT: (&str, Role) = ("CUT", Role::Cut);
const MARK: (&str, Role) = ("MARK", Role::Mark);

fn refused(objects: &[Object], settings: &Settings) -> Vec<Notice> {
    let notices = match prepare(objects, settings) {
        Ok(p) => panic!("{} part(s) instead of a refusal", p.parts),
        Err(notices) => notices,
    };
    assert!(!notices.is_empty());
    notices
}

/// One notice, about exactly these objects, with these words in it.
fn stops(objects: &[Object], settings: &Settings, handles: &[&str], words: &[&str]) {
    let notices = refused(objects, settings);
    assert_eq!(notices.len(), 1, "{notices:#?}");
    assert_eq!(notices[0].handles, handles, "{notices:#?}");
    for word in words {
        assert!(notices[0].text.contains(word), "{word}: {notices:#?}");
    }
}

/// An oblong with a round end, as loose lines and an arc in no order.
fn loose(at: P) -> Vec<Object> {
    let p = |x: f64, y: f64| [at[0] + x, at[1] + y];
    vec![
        line("1", "CUT", p(40.0, 20.0), p(0.0, 20.0)),
        arc("2", "CUT", p(40.0, 10.0), 10.0, 270.0, 90.0),
        line("3", "CUT", p(0.0, 0.0), p(40.0, 0.0)),
        line("4", "CUT", p(0.0, 0.0), p(0.0, 20.0)),
    ]
}

fn plate() -> Object {
    rect("10", "CUT", [0.0, 0.0], 100.0, 60.0)
}

#[test]
fn loose_lines_and_arcs_make_one_part() {
    let mut s = settings(&[CUT]);
    s.copies = 3;
    let (prepared, layout) = run(&loose([500.0, 300.0]), &s);
    assert_eq!(prepared.parts, 1);
    assert_eq!(prepared.notes, []);
    assert_eq!((layout.asked, layout.copies.len()), (3, 3));
    assert_eq!(layout.unplaced, []);
    assert!(
        layout
            .copies
            .iter()
            .all(|c| c.members == ["1", "2", "3", "4"])
    );
}

#[test]
fn a_hole_of_two_arcs_goes_with_its_part() {
    let objects = [
        arc("11", "CUT", [30.0, 30.0], 8.0, 0.0, 180.0),
        plate(),
        arc("12", "CUT", [30.0, 30.0], 8.0, 180.0, 0.0),
    ];
    let (prepared, layout) = run(&objects, &settings(&[CUT]));
    assert_eq!(prepared.parts, 1);
    assert_eq!(members(&layout, 0), ["11", "10", "12"]);
}

#[test]
fn a_hole_on_another_layer_goes_with_its_part() {
    let objects = [plate(), circle("11", "HOLES", [30.0, 30.0], 8.0)];
    let (prepared, layout) = run(&objects, &settings(&[CUT, ("HOLES", Role::Cut)]));
    assert_eq!(prepared.parts, 1);
    assert_eq!(members(&layout, 0), ["10", "11"]);
}

#[test]
fn a_hole_that_is_not_selected_stops_the_nest() {
    let hole = unselected(circle("2F4", "HOLES", [30.0, 30.0], 8.0));
    let objects = [plate(), hole];
    let words = ["Part 1", "circle", "not selected"];
    let on_cut = settings(&[CUT, ("HOLES", Role::Cut)]);
    let on_mark = settings(&[CUT, ("HOLES", Role::Mark)]);
    let leave = "set HOLES to Leave out";
    stops(&objects, &on_mark, &["2F4"], &[leave]);
    // Where the layer has another hole, to leave it out would cost that one too.
    let more = [&objects[..], &[circle("2F5", "HOLES", [70.0, 30.0], 8.0)]].concat();
    stops(&more, &on_cut, &["2F4"], &["move it to a layer of its own"]);
    stops(&objects, &on_cut, &["2F4"], &words);
    // A layer that nobody has decided about is not one to leave out.
    stops(&objects, &settings(&[CUT]), &["2F4"], &words);
    let left = settings(&[CUT, ("HOLES", Role::LeaveOut)]);
    let (prepared, layout) = run(&objects, &left);
    assert_eq!(members(&layout, 0), ["10"]);
    assert_eq!(prepared.notes.len(), 1);
    assert_eq!(prepared.notes[0].text, "layer HOLES (1 object)");
}

#[test]
fn a_selected_layer_without_a_role_is_asked_about() {
    let objects = [plate(), circle("11", "HOLES", [30.0, 30.0], 8.0)];
    let words = ["HOLES has no role", "choose Cut"];
    stops(&objects, &settings(&[CUT]), &["11"], &words);
}

#[test]
fn a_hole_that_is_a_block_stops_the_nest() {
    let block = |bounds| object("2F4", "HOLES", unsupported("block", bounds, true));
    let inside = block(Some([20.0, 20.0, 40.0, 40.0]));
    let roles = settings(&[CUT, ("HOLES", Role::Cut)]);
    let words = ["Part 1", "block"];
    stops(&[plate(), inside.clone()], &roles, &["2F4"], &words);
    stops(
        &[plate(), unselected(inside.clone())],
        &roles,
        &["2F4"],
        &words,
    );
    // Half inside, all round it, and nobody knows where.
    let across = block(Some([90.0, 20.0, 140.0, 40.0]));
    stops(&[plate(), across], &roles, &["2F4"], &words);
    let round = block(Some([-10.0, -10.0, 140.0, 90.0]));
    let words = ["1 part lies inside block 2F4", "explode it"];
    stops(&[plate(), round], &roles, &["2F4"], &words);
    stops(&[plate(), block(None)], &roles, &["2F4"], &["block"]);
    let left = settings(&[CUT, ("HOLES", Role::LeaveOut)]);
    assert_eq!(prepare(&[plate(), inside], &left).unwrap().parts, 1);
    // Beside the part it is only named.
    let beside = block(Some([120.0, 20.0, 140.0, 40.0]));
    let (prepared, _) = run(&[plate(), beside], &roles);
    assert_eq!(prepared.notes.len(), 1);
    assert_eq!(prepared.notes[0].handles, ["2F4"]);
}

#[test]
fn dimensions_are_named_and_never_stop_the_nest() {
    let bounds = Some([-5.0, -5.0, 105.0, 65.0]);
    let dimension = object("31", "DIM", unsupported("dimension", bounds, false));
    let roles = settings(&[CUT, ("DIM", Role::Mark)]);
    for objects in [
        [plate(), dimension.clone()],
        [plate(), unselected(dimension)],
    ] {
        let (prepared, layout) = run(&objects, &roles);
        assert_eq!(members(&layout, 0), ["10"]);
        assert_eq!(prepared.notes.len(), 1);
        assert_eq!(prepared.notes[0].handles, ["31"]);
        assert!(prepared.notes[0].text.contains("1 dimension"));
    }
}

/// Not what the plan had in mind: a part in a hole looks like a frame round a plate, a countersink
/// or an engraving, so this version asks.
#[test]
fn a_part_inside_another_parts_hole_is_asked_about() {
    let objects = [
        plate(),
        rect("11", "CUT", [10.0, 10.0], 80.0, 40.0),
        circle("12", "CUT", [50.0, 30.0], 15.0),
        circle("13", "CUT", [50.0, 30.0], 5.0),
        text("14", "MARK", [50.0, 40.0]),
    ];
    let notices = refused(&objects, &settings(&[CUT, MARK]));
    let says =
        "Circle 12 on layer CUT lies inside a hole. A countersink or groove: move polyline 11";
    assert!(notices[0].text.starts_with(says), "{notices:?}");
    assert_eq!(notices[0].handles, ["12"]);
}

#[test]
fn a_drawn_part_goes_back_into_a_hole_when_there_is_no_other_room() {
    let mut s = settings(&[CUT]);
    s.sheet = [112.0, 72.0];
    let hole = rect("11", "CUT", [10.0, 10.0], 80.0, 40.0);
    let objects = [plate(), hole, rect("12", "CUT", [200.0, 0.0], 60.0, 30.0)];
    let (_, layout) = run(&objects, &s);
    assert_eq!((layout.copies.len(), layout.sheets), (2, 1));
}

#[test]
fn an_edge_that_two_parts_share_is_named() {
    let mut objects = vec![
        line("1", "CUT", [40.0, 0.0], [0.0, 0.0]),
        line("2", "CUT", [0.0, 0.0], [0.0, 30.0]),
        line("3", "CUT", [0.0, 30.0], [40.0, 30.0]),
        line("5", "CUT", [40.0, 0.0], [90.0, 0.0]),
        line("6", "CUT", [90.0, 0.0], [90.0, 30.0]),
        line("7", "CUT", [90.0, 30.0], [40.0, 30.0]),
        line("4A", "CUT", [40.0, 0.0], [40.0, 30.0]),
    ];
    let s = settings(&[CUT]);
    stops(&objects, &s, &["4A"], &["share"]);
    // Drawn twice, once for each part, the pieces still can't be told apart.
    objects.push(line("4B", "CUT", [40.0, 30.0], [40.0, 0.0]));
    stops(&objects, &s, &["4A", "4B"], &["share"]);
    // A shared arc.
    objects.truncate(6);
    objects.push(arc("4C", "CUT", [40.0, 15.0], 15.0, 270.0, 90.0));
    stops(&objects, &s, &["4C"], &["share"]);
    // One long edge that a second part leans on: its own outline is open.
    let leaning = [
        line("1", "CUT", [40.0, 0.0], [40.0, 50.0]),
        line("2", "CUT", [40.0, 50.0], [0.0, 50.0]),
        line("3", "CUT", [0.0, 50.0], [0.0, 0.0]),
        line("4", "CUT", [0.0, 0.0], [40.0, 0.0]),
        line("5", "CUT", [40.0, 10.0], [90.0, 10.0]),
        line("6", "CUT", [90.0, 10.0], [90.0, 30.0]),
        line("7", "CUT", [90.0, 30.0], [40.0, 30.0]),
    ];
    stops(&leaning, &s, &["5", "7"], &["open"]);
}

#[test]
fn whole_outlines_may_lie_edge_to_edge() {
    let objects = [
        rect("1", "CUT", [0.0, 0.0], 40.0, 30.0),
        rect("2", "CUT", [40.0, 0.0], 40.0, 30.0),
        rect("3", "CUT", [80.0, 30.0], 40.0, 30.0),
        text("4", "MARK", [41.0, 1.0]),
    ];
    let (prepared, layout) = run(&objects, &settings(&[CUT, MARK]));
    assert_eq!(prepared.parts, 3);
    assert_eq!(members(&layout, 0), ["1"]);
    assert_eq!(members(&layout, 1), ["2", "4"]);
}

#[test]
fn the_same_outline_twice_is_cut_once() {
    let mut again = plate();
    again.handle = "20".into();
    if let Geometry::Polyline { vertices, .. } = &mut again.geometry {
        vertices.rotate_left(2);
        vertices.reverse();
    }
    let objects = [
        plate(),
        circle("11", "CUT", [30.0, 30.0], 8.0),
        again,
        arc("21", "CUT", [30.0, 30.0], 8.0, 90.0, 450.0),
    ];
    let (prepared, layout) = run(&objects, &settings(&[CUT]));
    assert_eq!(prepared.parts, 1);
    assert_eq!(members(&layout, 0), ["10", "11"]);
    let named: Vec<_> = prepared.notes.iter().flat_map(|n| &n.handles).collect();
    assert_eq!(named, ["20", "21"]);
    // Drawn again in pieces: which of the two is meant is for the person to say.
    let mut pieces = vec![rect("9", "CUT", [0.0, 0.0], 40.0, 20.0)];
    pieces.extend([
        line("1", "CUT", [0.0, 0.0], [40.0, 0.0]),
        line("2", "CUT", [40.0, 0.0], [40.0, 20.0]),
        line("3", "CUT", [40.0, 20.0], [0.0, 20.0]),
        line("4", "CUT", [0.0, 20.0], [0.0, 0.0]),
    ]);
    stops(
        &pieces,
        &settings(&[CUT]),
        &["9", "1", "2", "3", "4"],
        &["twice"],
    );
}

#[test]
fn an_open_outline_is_named_at_its_ends() {
    let mut objects = loose([0.0, 0.0]);
    objects.remove(3);
    stops(&objects, &settings(&[CUT]), &["1", "3"], &["open"]);
    // A gap too small to see, and one that is only rounding.
    let gap = |size: f64| {
        let mut objects = loose([0.0, 0.0]);
        objects[3] = line("4", "CUT", [0.0, size], [0.0, 20.0]);
        objects
    };
    stops(
        &gap(0.05),
        &settings(&[CUT]),
        &["3", "4"],
        &["open", "0.05"],
    );
    assert_eq!(run(&gap(0.002), &settings(&[CUT])).0.parts, 1);
    // In metres the same gap is a small number.
    let mut s = settings(&[CUT]);
    s.unit_mm = 1000.0;
    stops(&gap(0.00005), &s, &["3", "4"], &["0.00005 m apart"]);
    // An open line on a Cut layer inside a part.
    let slit = [plate(), line("12", "CUT", [10.0, 10.0], [50.0, 10.0])];
    stops(&slit, &settings(&[CUT]), &["12"], &["open", "Mark"]);
    // Every one of them is named at once.
    let two = [
        plate(),
        line("12", "CUT", [10.0, 10.0], [50.0, 10.0]),
        line("13", "CUT", [10.0, 20.0], [50.0, 20.0]),
    ];
    assert_eq!(refused(&two, &settings(&[CUT])).len(), 2);
}

#[test]
fn a_bend_line_across_a_part_goes_with_it() {
    let bend = |from: f64, to: f64| line("11", "BEND", [from, 0.0], [to, 60.0]);
    let roles = settings(&[CUT, ("BEND", Role::Mark)]);
    let (_, layout) = run(&[plate(), bend(50.0, 50.0)], &roles);
    assert_eq!(members(&layout, 0), ["10", "11"]);
    // It reaches over the next part too, so it belongs to neither.
    let next = rect("12", "CUT", [105.0, 0.0], 50.0, 60.0);
    let long = line("11", "BEND", [0.0, 30.0], [155.0, 30.0]);
    let notices = refused(&[plate(), next, long], &roles);
    assert!(notices.iter().all(|n| n.handles == ["11"]));
    // Out through a notch and in again: its ends alone would not show it.
    let notched = [
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 20.0],
        [60.0, 20.0],
        [60.0, 0.0],
        [100.0, 0.0],
    ];
    let mut points = notched.to_vec();
    points.extend([[100.0, 60.0], [0.0, 60.0]]);
    let over = line("11", "BEND", [10.0, 10.0], [90.0, 10.0]);
    let objects = [polyline("10", "CUT", &points, true), over];
    stops(&objects, &roles, &["11"], &["Part 1", "line"]);
}

#[test]
fn a_marking_circle_is_no_hole() {
    let circle = circle("11", "MARK", [50.0, 50.0], 40.0);
    let objects = [
        rect("10", "CUT", [0.0, 0.0], 100.0, 100.0),
        circle,
        rect("12", "CUT", [200.0, 0.0], 40.0, 40.0),
    ];
    let mut s = settings(&[CUT, MARK]);
    s.sheet = [112.0, 112.0];
    let (_, layout) = run(&objects, &s);
    assert_eq!(members(&layout, 0), ["10", "11"]);
    assert_eq!(layout.sheets, 2);
    s.roles.insert("MARK".into(), Role::Cut);
    assert_eq!(run(&objects, &s).1.sheets, 1);
}

#[test]
fn a_text_inside_goes_along_and_one_outside_is_named() {
    let objects = [
        text("21", "MARK", [50.0, 30.0]),
        plate(),
        text("22", "MARK", [50.0, 70.0]),
        text("23", "CUT", [10.0, 10.0]),
    ];
    let (prepared, layout) = run(&objects, &settings(&[CUT, MARK]));
    assert_eq!(members(&layout, 0), ["21", "10", "23"]);
    assert_eq!(prepared.notes.len(), 1);
    assert_eq!(prepared.notes[0].text, "1 text outside every part");
    assert_eq!(prepared.notes[0].handles, ["22"]);
}

#[test]
fn inches_stay_inches() {
    let objects = [
        rect("10", "CUT", [100.0, 50.0], 10.0, 5.0),
        circle("11", "CUT", [102.0, 52.0], 0.5),
    ];
    let mut s = settings(&[CUT]);
    s.sheet = [24.0, 12.0];
    (s.gap, s.margin, s.unit_mm, s.copies) = (0.125, 0.25, 25.4, 4);
    let (_, layout) = run(&objects, &s);
    assert_eq!((layout.sheets, layout.copies.len()), (1, 4));
    // As millimetres the same numbers make a drawing 25 times as small, and it nests alike.
    s.unit_mm = 1.0;
    assert_eq!(run(&objects, &s).1.sheets, 1);
}

fn ellipse(handle: &str, layer: &str, center: P) -> Object {
    let geometry = Geometry::Ellipse {
        center,
        major: [12.0, 5.0],
        ratio: 0.4,
        start_deg: 0.0,
        end_deg: 360.0,
    };
    object(handle, layer, geometry)
}

/// A closed cubic spline that starts and ends at `at`.
fn spline(handle: &str, layer: &str, at: P) -> Object {
    let p = |x: f64, y: f64| [at[0] + x, at[1] + y];
    let geometry = Geometry::Spline {
        degree: 3,
        control_points: vec![
            p(0.0, 0.0),
            p(15.0, -10.0),
            p(25.0, 10.0),
            p(12.0, 22.0),
            p(-8.0, 14.0),
            p(0.0, 0.0),
        ],
        knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 3.0, 3.0, 3.0],
        weights: vec![],
        closed: true,
    };
    object(handle, layer, geometry)
}

#[test]
fn an_ellipse_and_a_spline_are_holes() {
    let mut objects = vec![
        plate(),
        ellipse("11", "CUT", [20.0, 30.0]),
        spline("12", "CUT", [55.0, 25.0]),
        // The same shapes as marks.
        ellipse("13", "MARK", [20.0, 30.0]),
        spline("14", "MARK", [57.0, 27.0]),
    ];
    let mut s = settings(&[CUT, MARK]);
    (s.turning, s.copies) = (Turning::Any, 3);
    let (prepared, layout) = run(&objects, &s);
    assert_eq!(prepared.parts, 1);
    assert_eq!(members(&layout, 0), ["10", "11", "12", "13", "14"]);
    // Out over the edge.
    objects[2] = spline("12", "CUT", [80.0, 25.0]);
    let notices = refused(&objects[..3], &s);
    assert_eq!(notices[0].handles, ["10", "12"]);
}

#[test]
fn what_cannot_be_read_inside_a_part_stops_the_nest() {
    let bounds = Some([20.0, 20.0, 40.0, 40.0]);
    for what in ["spline by fit points", "mirrored circle"] {
        let inside = object("2F4", "CUT", unsupported(what, bounds, true));
        stops(
            &[plate(), inside],
            &settings(&[CUT]),
            &["2F4"],
            &["Part 1", what],
        );
    }
    // A radius that is no number, and a spline whose knots don't fit its points.
    let broken = circle("2F4", "CUT", [30.0, 30.0], f64::NAN);
    stops(&[plate(), broken], &settings(&[CUT]), &["2F4"], &["circle"]);
    let mut short = spline("2F4", "CUT", [55.0, 25.0]);
    if let Geometry::Spline { knots, .. } = &mut short.geometry {
        knots.pop();
    }
    stops(&[plate(), short], &settings(&[CUT]), &["2F4"], &["spline"]);
}

#[test]
fn nothing_to_nest_is_said() {
    let s = settings(&[CUT, MARK]);
    stops(&[unselected(plate())], &s, &[], &["select"]);
    stops(&[], &s, &[], &["select"]);
    stops(&[text("1", "MARK", [0.0, 0.0])], &s, &[], &["Cut"]);
    let block = object(
        "5",
        "0",
        unsupported("block", Some([0.0, 0.0, 9.0, 9.0]), true),
    );
    let s = settings(&[CUT, ("0", Role::Mark)]);
    stops(&[block], &s, &["5"], &["block"]);
}

#[test]
fn a_part_larger_than_the_sheet_is_named_and_the_others_are_nested() {
    let objects = [
        rect("1", "CUT", [0.0, 0.0], 500.0, 400.0),
        rect("2", "CUT", [600.0, 0.0], 50.0, 40.0),
    ];
    let mut s = settings(&[CUT]);
    s.copies = 2;
    let (_, layout) = run(&objects, &s);
    assert_eq!((layout.asked, layout.copies.len()), (4, 2));
    assert!(layout.copies.iter().all(|c| c.part == 1));
    assert_eq!(layout.unplaced.len(), 1);
    assert!(layout.unplaced[0].text.starts_with("2 of part 1 "));
    assert_eq!(layout.unplaced[0].handles, ["1"]);
    assert!(
        layout.unplaced[0]
            .text
            .contains("its 500 x 400 mm does not fit")
    );
    let units = [(25.4, " inches "), (1000.0, " m "), (3.0, " x 400 does")];
    for (unit_mm, says) in units {
        s.unit_mm = unit_mm;
        let text = run(&objects, &s).1.unplaced[0].text.clone();
        assert!(text.contains(says), "{text}");
    }
    s.unit_mm = 1.0;
    // Alone it leaves nothing to place.
    let (_, layout) = run(&objects[..1], &s);
    assert_eq!(
        (layout.asked, layout.sheets, layout.copies.len()),
        (2, 0, 0)
    );
}

#[test]
fn the_turning_decides_what_fits() {
    let placed = |w: f64, h: f64, turning: Turning| {
        let mut s = settings(&[CUT]);
        s.turning = turning;
        let (_, layout) = run(&[rect("1", "CUT", [7.0, 7.0], w, h)], &s);
        layout.copies.len()
    };
    assert_eq!(placed(180.0, 280.0, Turning::None), 0);
    assert_eq!(placed(180.0, 280.0, Turning::Quarter), 1);
    // The margin counts: 290 x 190 is all there is.
    assert_eq!(placed(291.0, 100.0, Turning::Quarter), 0);
    // From corner to corner.
    assert_eq!(placed(320.0, 10.0, Turning::Quarter), 0);
    assert_eq!(placed(320.0, 10.0, Turning::Any), 1);
}

#[test]
fn a_second_run_does_not_take_the_first_ones_result() {
    let first = [plate(), circle("11", "CUT", [30.0, 30.0], 8.0)];
    let s = settings(&[CUT]);
    let (_, before) = run(&first, &s);
    let mut all = first.to_vec();
    all.push(rect("A1", "NEST_SHEET", [150.0, 0.0], 300.0, 200.0));
    all.push(rect("A2", "nest_cut", [155.0, 5.0], 100.0, 60.0));
    all.push(circle("A3", "NEST_CUT", [180.0, 35.0], 8.0));
    let block = unsupported("block", Some([170.0, 100.0, 180.0, 110.0]), true);
    all.push(object("A4", "NEST_X", block));
    let (prepared, after) = run(&all, &s);
    assert_eq!(prepared.parts, 1);
    assert_eq!(members(&after, 0), members(&before, 0));
    assert_eq!(prepared.notes.len(), 1);
    assert_eq!(prepared.notes[0].handles, ["A1", "A2", "A3", "A4"]);
    assert!(prepared.notes[0].text.contains("NEST_"));
    let old: Vec<_> = all[2..].iter().cloned().map(unselected).collect();
    let quiet = [&first[..], &old].concat();
    assert_eq!(prepare(&quiet, &s).unwrap().notes, []);
}

#[test]
fn layers_that_are_left_out_are_counted() {
    let mut objects = vec![plate()];
    objects.extend((0..6).map(|i| text(&format!("N{i}"), "NOTES", [5.0, 5.0 * i as f64])));
    let (prepared, _) = run(&objects, &settings(&[CUT, ("NOTES", Role::LeaveOut)]));
    assert_eq!(prepared.notes.len(), 1);
    assert_eq!(prepared.notes[0].text, "layer NOTES (6 objects)");
}

#[test]
fn what_lies_beside_the_parts_is_nobodys_business() {
    let objects = [
        plate(),
        // The next part, edge to edge, and a frame round the drawing.
        unselected(rect("11", "CUT", [100.0, 0.0], 50.0, 60.0)),
        unselected(rect("12", "FRAME", [-50.0, -50.0], 400.0, 300.0)),
        unselected(circle("13", "CUT", [200.0, 30.0], 8.0)),
    ];
    let left = settings(&[CUT, ("FRAME", Role::LeaveOut)]);
    let (prepared, layout) = run(&objects, &left);
    assert_eq!(prepared.notes, []);
    assert_eq!(members(&layout, 0), ["10"]);
    // One that reaches into the part isn't beside it.
    let over = [
        plate(),
        unselected(line("14", "AXIS", [-10.0, 30.0], [20.0, 30.0])),
    ];
    stops(&over, &settings(&[CUT]), &["14"], &["Part 1", "line"]);
}

#[test]
fn outlines_that_cross_are_named() {
    let objects = [plate(), rect("11", "CUT", [90.0, 20.0], 40.0, 20.0)];
    stops(&objects, &settings(&[CUT]), &["10", "11"], &["cross"]);
    // A hole that touches the edge is none.
    let objects = [plate(), rect("11", "CUT", [0.0, 20.0], 40.0, 20.0)];
    stops(&objects, &settings(&[CUT]), &["10", "11"], &["Part 1"]);
    // A figure of eight.
    let eight = [[0.0, 0.0], [9.0, 9.0], [9.0, 0.0], [0.0, 9.0]];
    let eight = polyline("9", "CUT", &eight, true);
    stops(&[eight], &settings(&[CUT]), &["9"], &["cross"]);
    // Two squares on a string.
    let string = [
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 5.0],
        [30.0, 5.0],
        [30.0, 0.0],
        [40.0, 0.0],
        [40.0, 10.0],
        [30.0, 10.0],
        [30.0, 5.0],
        [10.0, 5.0],
        [10.0, 10.0],
        [0.0, 10.0],
    ];
    let string = polyline("9", "CUT", &string, true);
    stops(&[string], &settings(&[CUT]), &["9"], &["cross"]);
}

#[test]
fn a_spike_on_an_outline_is_named() {
    // The laser would follow it into the next part, 30 mm out and back.
    let mut points = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 20.0], [130.0, 20.0]];
    points.extend([[100.0, 20.0], [100.0, 60.0], [0.0, 60.0]]);
    let spiked = polyline("5", "CUT", &points, true);
    stops(&[spiked], &settings(&[CUT]), &["5"], &["out"]);
}

#[test]
fn an_outline_with_a_relief_loop_keeps_what_lies_on_it() {
    // The outline comes back to (100, 50) after a small loop into the plate, which counts as plate.
    let points = [
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 50.0],
        [90.0, 55.0],
        [90.0, 45.0],
        [100.0, 50.0],
        [100.0, 100.0],
        [0.0, 100.0],
    ];
    let objects = [
        circle("1", "CUT", [30.0, 30.0], 5.0),
        polyline("2", "CUT", &points, true),
        circle("3", "MARK", [93.0, 50.0], 1.0),
    ];
    let mut s = settings(&[CUT, MARK]);
    (s.copies, s.turning) = (4, Turning::Any);
    let (prepared, layout) = run(&objects, &s);
    assert_eq!(prepared.parts, 1);
    assert_eq!(members(&layout, 0), ["1", "2", "3"]);
}

#[test]
fn far_from_the_origin_and_full_of_holes() {
    // Map coordinates, and more points than one polygon of the engine may have.
    let (x, y) = (512_345.678, 4_812_345.123);
    let mut objects = vec![rect("P", "CUT", [x, y], 280.0, 180.0)];
    for i in 0..400 {
        let at = [
            x + 6.0 + 10.0 * f64::from(i % 27),
            y + 6.0 + 10.0 * f64::from(i / 27),
        ];
        objects.push(circle(&format!("H{i}"), "CUT", at, 3.0));
    }
    let mut s = settings(&[CUT]);
    s.copies = 4;
    let started = std::time::Instant::now();
    let (prepared, layout) = run(&objects, &s);
    assert_eq!(prepared.parts, 1);
    assert_eq!(members(&layout, 0).len(), 401);
    // The engine alone takes a minute over so many holes.
    assert!(started.elapsed().as_secs() < 20);
}

#[test]
fn settings_that_cannot_work_are_explained() {
    let with = |change: fn(&mut Settings)| {
        let mut s = settings(&[CUT]);
        change(&mut s);
        refused(&[plate()], &s)
    };
    type Change = fn(&mut Settings);
    let cases: [(Change, &str); 10] = [
        (|s| s.sheet[0] = 0.0, "sheet"),
        (|s| s.sheet[1] = f64::NAN, "sheet"),
        (|s| s.gap = -1.0, "gap"),
        (|s| s.margin = 100.0, "margin"),
        (|s| s.margin = -0.1, "margin"),
        (|s| s.copies = 0, "copies"),
        (|s| s.copies = 20_000, "copies"),
        (|s| s.seconds = 0.0, "time"),
        (|s| s.seconds = 1e9, "time"),
        (|s| s.unit_mm = 0.0, "unit"),
    ];
    for (change, word) in cases {
        let notices = with(change);
        assert!(notices[0].text.contains(word), "{word}: {notices:?}");
    }
    let twice = [plate(), plate()];
    stops(&twice, &settings(&[CUT]), &["10"], &["handle"]);
}

#[test]
fn a_layers_role_is_guessed_from_what_is_on_it() {
    let mut objects = loose([500.0, 0.0]);
    objects.extend([
        rect("10", "PLATE", [0.0, 0.0], 9.0, 9.0),
        line("11", "PLATE", [0.0, 0.0], [5.0, 5.0]),
        line("12", "LINES", [0.0, 0.0], [5.0, 5.0]),
        line("13", "LINES", [5.0, 5.0], [9.0, 5.0]),
        text("14", "TEXT", [0.0, 0.0]),
        object("15", "BLOCKS", unsupported("block", None, true)),
        circle("19", "BLOCKS", [1e300, 0.0], f64::INFINITY),
        rect("16", "NEST_CUT", [0.0, 0.0], 9.0, 9.0),
        unselected(rect("17", "OTHER", [0.0, 0.0], 9.0, 9.0)),
        unselected(rect("18", "TEXT", [0.0, 0.0], 9.0, 9.0)),
        // Holes on the layer of their plate, and names that say something.
        rect("20", "SKETCH", [100.0, 0.0], 90.0, 60.0),
        circle("21", "SKETCH", [130.0, 30.0], 9.0),
        circle("22", "ENGRAVING", [300.0, 30.0], 9.0),
        circle("23", "Biegelinien", [300.0, 90.0], 9.0),
    ]);
    let roles: Vec<_> = guess_roles(&objects).into_iter().collect();
    let expected = [
        ("BLOCKS", Role::Mark),
        ("Biegelinien", Role::Mark),
        ("CUT", Role::Cut),
        ("ENGRAVING", Role::Mark),
        ("LINES", Role::Mark),
        ("PLATE", Role::Cut),
        ("SKETCH", Role::Cut),
        ("TEXT", Role::Mark),
    ];
    assert_eq!(roles, expected.map(|(l, r)| (l.to_string(), r)));
}

#[test]
fn what_was_understood_is_said() {
    let mut objects = vec![
        plate(),
        circle("11", "CUT", [30.0, 30.0], 8.0),
        circle("12", "CUT", [70.0, 30.0], 8.0),
        text("13", "MARK", [50.0, 5.0]),
        rect("14", "CUT", [200.0, 0.0], 40.0, 20.123456),
    ];
    let mut s = settings(&[CUT, MARK]);
    let says =
        |o: &[Object], s: &Settings| prepare(o, s).unwrap_or_else(|n| panic!("{n:?}")).understood;
    let all = "2 parts, 2 holes, 1 mark. Largest part 100 x 60 mm with 2 holes.";
    assert_eq!(says(&objects, &s), all);
    objects.drain(..4);
    s.unit_mm = 25.4;
    let one = "1 part, 0 holes, 0 marks. Largest part 40 x 20.123 inches with 0 holes.";
    assert_eq!(says(&objects, &s), one);
}
