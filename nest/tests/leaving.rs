//! "Leave out" is said of a whole layer, and may only ever cost the drawing's frame.
mod common;
use common::*;
use nest::*;

/// An A3 frame round four plates with a hole each, on these layers.
fn framed([frame, plates, holes]: [&str; 3]) -> Vec<Object> {
    let mut objects = vec![rect("F", frame, [0.0, 0.0], 420.0, 297.0)];
    for i in 0..4 {
        let x = 20.0 + 95.0 * f64::from(i);
        objects.push(rect(&format!("P{i}"), plates, [x, 60.0], 80.0, 100.0));
        objects.push(circle(&format!("H{i}"), holes, [x + 20.0, 90.0], 5.0));
    }
    objects
}

const WHOLE: [&str; 4] = ["P0 H0", "P1 H1", "P2 H2", "P3 H3"];

fn stops(objects: &[Object], s: &Settings, says: &str, handles: &[&str]) -> Notice {
    let notices = parts_of(objects, s).expect_err("a layer was left out with parts on it");
    assert!(notices[0].text.contains(says), "{says}: {notices:#?}");
    assert_eq!(notices[0].handles, handles, "{notices:#?}");
    notices[0].clone()
}

/// Does what the refusal says: the frame goes to a layer of its own, which is left out.
fn follow(objects: &[Object], s: &Settings, parts: &[&str]) {
    let (mut objects, mut s) = (objects.to_vec(), s.clone());
    let old = std::mem::replace(&mut named(&mut objects, "F").layer, "X".into());
    s.roles.insert("X".into(), Role::LeaveOut);
    s.roles.insert(old, Role::Cut);
    objects.iter_mut().for_each(|o| o.selected = true);
    assert_eq!(parts_of(&objects, &s).unwrap(), parts);
}

#[test]
fn a_layer_with_the_frame_and_the_plates_is_not_left_out() {
    let objects = framed(["0", "0", "HOLES"]);
    let s = settings(&[("0", Role::LeaveOut), ("HOLES", Role::Cut)]);
    let says = "Layer 0 holds the frame and also 4 outlines of your parts. Move the frame to a layer of its own";
    stops(&objects, &s, says, &["P0", "P1", "P2", "P3"]);
    follow(&objects, &s, &WHOLE);
}

#[test]
fn a_layer_with_the_frame_and_the_holes_is_not_left_out() {
    let objects = framed(["0", "CUT", "0"]);
    let s = settings(&[("0", Role::LeaveOut), ("CUT", Role::Cut)]);
    let says = "Layer 0 holds the frame and also 4 outlines of your parts. Move the frame to a layer of its own";
    stops(&objects, &s, says, &["H0", "H1", "H2", "H3"]);
    follow(&objects, &s, &WHOLE);
    // With only the plates selected, nothing advises to leave it out, and it can't be.
    let mut chosen = objects.clone();
    for o in chosen.iter_mut().filter(|o| o.layer == "0") {
        o.selected = false;
    }
    let asked = settings(&[("0", Role::Mark), ("CUT", Role::Cut)]);
    for n in parts_of(&chosen, &asked).expect_err("the holes") {
        assert!(!n.text.contains("set 0 to Leave out"), "{n:?}");
    }
    stops(&chosen, &s, says, &["H0", "H1", "H2", "H3"]);
    follow(&chosen, &s, &WHOLE);
}

#[test]
fn only_the_outermost_outline_may_be_left_out() {
    // A frame of two lines looks like a plate in a frame.
    let mut double = framed(["FRAME", "CUT", "CUT"]);
    double.push(rect("I", "FRAME", [5.0, 5.0], 410.0, 287.0));
    let s = settings(&[("FRAME", Role::LeaveOut), ("CUT", Role::Cut)]);
    let n = stops(&double, &s, "also 1 outline of your parts", &["I"]);
    assert!(
        n.text.contains("frame of two lines: erase the inner one"),
        "{n:?}"
    );
    double.pop();
    let p = prepare(&double, &s).unwrap_or_else(|n| panic!("{n:?}"));
    let says = "4 parts, 4 holes, 0 marks. Largest part 80 x 100 mm with 1 hole. 4 parts lie inside an outline on layer FRAME that is left out.";
    assert_eq!(p.understood, says);
    // Word for word the warning, so that a panel need not show both.
    assert!(p.understood.ends_with(&p.warnings[0].text));
    assert_eq!(parts_of(&double, &s).unwrap(), WHOLE);
    // Whatever goes round it, and whatever becomes of that.
    for role in [Role::Cut, Role::Mark, Role::LeaveOut] {
        for selected in [true, false] {
            let mut more = double.clone();
            let mut paper = rect("E", "PAPER", [-9.0, -9.0], 500.0, 400.0);
            paper.selected = selected;
            more.push(paper);
            let mut s = s.clone();
            s.roles.insert("PAPER".into(), role);
            assert!(parts_of(&more, &s).is_err(), "{role:?} {selected}");
        }
    }
    // A title's box holds no part and lies in none.
    double.push(rect("T", "FRAME", [300.0, 5.0], 115.0, 40.0));
    double.push(text("T1", "FRAME", [310.0, 20.0]));
    assert_eq!(parts_of(&double, &s).unwrap(), WHOLE);
    // A layer that has no outline round parts is the person's own affair.
    let drill = settings(&[("0", Role::Cut), ("HOLES", Role::LeaveOut)]);
    let plate = &framed(["0", "0", "HOLES"])[1..];
    assert_eq!(parts_of(plate, &drill).unwrap(), ["P0", "P1", "P2", "P3"]);
}

#[test]
fn a_plate_that_cannot_be_read_does_not_lose_its_holes() {
    let holes: Vec<Object> = (0..4)
        .map(|i| {
            circle(
                &format!("H{i}"),
                "HOLES",
                [30.0 + 45.0 * f64::from(i), 50.0],
                8.0,
            )
        })
        .collect();
    let cases = [
        ("mirrored polyline", "Mirror it back or draw it again."),
        ("tilted polyline", "Mirror it back or draw it again."),
        ("spline by fit points", "Draw it again."),
        ("damaged polyline", "Draw it again."),
    ];
    for (what, says) in cases {
        let plate = object(
            "8C",
            "PLATE",
            unsupported(what, Some([0.0, 0.0, 200.0, 100.0]), true),
        );
        let objects = [&[plate][..], &holes].concat();
        // No role lets it pass, and none is proposed.
        for role in [Role::Cut, Role::Mark, Role::LeaveOut] {
            let s = settings(&[("PLATE", role), ("HOLES", Role::Cut)]);
            let n = stops(
                &objects,
                &s,
                &format!("4 parts lie inside {what} 8C on layer PLATE (can't be read). {says}"),
                &["8C"],
            );
            assert!(!n.text.contains("Leave out"), "{n:?}");
        }
    }
    // A block may be the drawing's frame.
    let block = object(
        "8C",
        "PLATE",
        unsupported("block", Some([0.0, 0.0, 200.0, 100.0]), true),
    );
    let objects = [&[block][..], &holes].concat();
    let s = settings(&[("PLATE", Role::Cut), ("HOLES", Role::Cut)]);
    stops(
        &objects,
        &s,
        "A plate: explode it. The drawing's frame: set PLATE to Leave out.",
        &["8C"],
    );
    let left = settings(&[("PLATE", Role::LeaveOut), ("HOLES", Role::Cut)]);
    let p = prepare(&objects, &left).unwrap_or_else(|n| panic!("{n:?}"));
    assert!(
        p.understood
            .ends_with("4 parts lie inside an outline on layer PLATE that is left out.")
    );
    // Inside a part it is another matter.
    let plate = rect("P", "CUT", [0.0, 0.0], 200.0, 100.0);
    let small = object(
        "8C",
        "X",
        unsupported("block", Some([50.0, 40.0, 60.0, 50.0]), true),
    );
    let s = settings(&[("CUT", Role::Cut), ("X", Role::Mark)]);
    stops(
        &[plate, small],
        &s,
        "Explode it, or set X to Leave out.",
        &["8C"],
    );
}

#[test]
fn nothing_with_cuts_in_it_is_proposed_for_leaving_out() {
    // A groove round a hole, not selected.
    let objects = [
        rect("P", "CUT", [0.0, 0.0], 200.0, 100.0),
        unselected(circle("G", "GROOVE", [50.0, 50.0], 20.0)),
        circle("H", "HOLES", [50.0, 50.0], 8.0),
    ];
    let s = settings(&[
        ("CUT", Role::Cut),
        ("GROOVE", Role::Mark),
        ("HOLES", Role::Cut),
    ]);
    let n = stops(&objects, &s, "Select it too.", &["G"]);
    assert!(!n.text.contains("Leave out"), "{n:?}");
}

/// The panel shows about three lines of 57 letters.
#[test]
fn a_refusal_is_short_and_begins_with_what_helps() {
    let mut many = vec![rect("A07B", "FRAME", [0.0, 0.0], 3000.0, 2000.0)];
    for i in 0..30 {
        let at = [
            60.0 + 480.0 * f64::from(i % 6),
            60.0 + 380.0 * f64::from(i / 6),
        ];
        many.push(rect(&format!("A0{i:02}"), "CUT", at, 300.0, 200.0));
        for k in 0..2 {
            let c = [at[0] + 40.0 + 90.0 * f64::from(k), at[1] + 40.0];
            many.push(circle(&format!("B{k}{i:02}"), "CUT", c, 9.0));
        }
    }
    // The first one: the panel shows it and says how many more there are.
    let texts = |objects: &[Object], roles: &[(&str, Role)]| -> Vec<String> {
        let notices = parts_of(objects, &settings(roles)).expect_err("a refusal");
        notices.into_iter().take(1).map(|n| n.text).collect()
    };
    let both = [("FRAME", Role::Cut), ("CUT", Role::Cut)];
    let deep = texts(&many, &both);
    let says = "Circle B000 and 59 more on layer CUT lie inside a hole. The drawing's frame: set FRAME to Leave out.";
    assert!(deep[0].starts_with(says), "{deep:?}");
    // A sign, its letters on a layer of their own.
    let sign = [
        rect("P", "PLATE", [0.0, 0.0], 200.0, 100.0),
        rect("O", "LETTERS", [20.0, 20.0], 40.0, 60.0),
        rect("I", "LETTERS", [30.0, 30.0], 20.0, 40.0),
    ];
    let engraved = texts(&sign, &[("PLATE", Role::Cut), ("LETTERS", Role::Cut)]);
    assert!(
        engraved[0].contains("An engraving: set LETTERS to Mark."),
        "{engraved:?}"
    );
    let mut all = [deep, engraved].concat();
    all.extend(texts(&many, &[]));
    all.extend(texts(&many, &[("FRAME", Role::Mark), ("CUT", Role::Cut)]));
    all.extend(texts(&framed(["0", "0", "0"]), &[("0", Role::Cut)]));
    all.extend(texts(
        &framed(["0", "CUT", "0"]),
        &[("0", Role::LeaveOut), ("CUT", Role::Cut)],
    ));
    for role in [Role::Cut, Role::Mark, Role::LeaveOut] {
        all.extend(texts(
            &job(),
            &[
                ("OUTLINE", role),
                ("HOLES", Role::Cut),
                ("BEND", Role::Cut),
                ("NUMBERS", Role::Mark),
                ("FRAME", Role::Mark),
            ],
        ));
    }
    for text in all {
        assert!(text.len() <= 175, "{} letters: {text}", text.len());
    }
}

#[test]
fn the_panel_gets_the_question_for_each_layer() {
    let objects = framed(["0", "CUT", "0"]);
    let mut all = objects.clone();
    all.push(text("N", "TEXT", [0.0, -9.0]));
    let asked = proposals(&all);
    assert_eq!(asked.keys().collect::<Vec<_>>(), ["0", "CUT", "TEXT"]);
    assert_eq!(asked["TEXT"], Ok(Role::Mark));
    let frame = asked["0"].clone().unwrap_err();
    assert_eq!(frame.outlines, ["F"]);
    assert_eq!(frame.reason, "Goes round 4 others.");
    assert!(
        frame
            .text
            .starts_with("The outline on layer 0 goes round 4 others. Only the drawing's frame")
    );
    let plates = asked["CUT"].clone().unwrap_err();
    assert_eq!(plates.outlines, ["P0", "P1", "P2", "P3"]);
    assert_eq!(plates.reason, "Go round 4 others.");
    // The refusal says the same.
    let notices = parts_of(&all, &settings(&[])).unwrap_err();
    assert_eq!(notices[0].text, frame.text);
}
