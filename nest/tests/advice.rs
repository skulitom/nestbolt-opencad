//! Whoever does what a refusal says must not be worse off. Each piece of advice is followed here.
mod common;
use common::*;
use nest::*;

/// Asserts the refusal's words, follows them, and expects these parts.
fn follow(
    objects: &[Object],
    s: &Settings,
    advice: &str,
    change: impl FnOnce(&mut Vec<Object>, &mut Settings),
    parts: &[&str],
) {
    let notices = parts_of(objects, s).expect_err("a refusal");
    let says = notices.iter().any(|n| n.text.contains(advice));
    assert!(says, "{advice}: {notices:#?}");
    let (mut objects, mut s) = (objects.to_vec(), s.clone());
    change(&mut objects, &mut s);
    let found = parts_of(&objects, &s).unwrap_or_else(|n| panic!("{advice}: {n:#?}"));
    assert_eq!(found, parts, "{advice}");
}

fn role(layer: &str, role: Role) -> impl Fn(&mut Vec<Object>, &mut Settings) + use<'_> {
    move |_, s| {
        s.roles.insert(layer.into(), role);
    }
}

fn to_layer(handle: &str, layer: &str) -> impl Fn(&mut Vec<Object>, &mut Settings) {
    let (handle, layer) = (handle.to_string(), layer.to_string());
    move |o, s| {
        named(o, &handle).layer = layer.clone();
        s.roles.entry(layer.clone()).or_insert(Role::LeaveOut);
    }
}

fn select(handle: &str) -> impl Fn(&mut Vec<Object>, &mut Settings) {
    let handle = handle.to_string();
    move |o, _| named(o, &handle).selected = true
}

fn job_with(change: impl Fn(&mut Vec<Object>)) -> Vec<Object> {
    let mut objects = job();
    change(&mut objects);
    objects
}

/// The parts of the job, with one of them changed.
fn job_parts(change: impl Fn(&mut Vec<String>)) -> Vec<String> {
    let mut parts = JOB_PARTS.map(String::from).to_vec();
    change(&mut parts);
    parts
}

fn all(parts: &[String]) -> Vec<&str> {
    parts.iter().map(String::as_str).collect()
}

#[test]
fn about_layers_that_nobody_has_chosen() {
    let without = |layer: &str| {
        let mut s = job_roles(Role::LeaveOut);
        s.roles.remove(layer);
        s
    };
    let leave = "Only the drawing's frame and title: choose Leave out";
    follow(
        &job(),
        &without("FRAME"),
        leave,
        role("FRAME", Role::LeaveOut),
        &JOB_PARTS,
    );
    let cut = "A plate with holes: choose Cut";
    follow(
        &job(),
        &without("OUTLINE"),
        cut,
        role("OUTLINE", Role::Cut),
        &JOB_PARTS,
    );
    let mark = "Countersinks, grooves or bend lines: choose Mark";
    follow(
        &job(),
        &without("BEND"),
        mark,
        role("BEND", Role::Mark),
        &JOB_PARTS,
    );
    let holes = "Outlines and holes: choose Cut";
    follow(
        &job(),
        &without("HOLES"),
        holes,
        role("HOLES", Role::Cut),
        &JOB_PARTS,
    );
    let along = "What only goes along with a part: choose Mark";
    follow(
        &job(),
        &without("NUMBERS"),
        along,
        role("NUMBERS", Role::Mark),
        &JOB_PARTS,
    );
    // A solid plate on the layer of the frame.
    let solid = job_with(|o| o.push(rect("X", "FRAME", [800.0, 300.0], 90.0, 60.0)));
    let apart = |o: &mut Vec<Object>, s: &mut Settings| {
        named(o, "X").layer = "OUTLINE".into();
        s.roles.insert("FRAME".into(), Role::LeaveOut);
    };
    let more = job_parts(|p| p.push("X".into()));
    follow(&solid, &without("FRAME"), leave, apart, &all(&more));
    follow(
        &solid,
        &job_roles(Role::Cut),
        "set FRAME to Leave out",
        apart,
        &all(&more),
    );
}

#[test]
fn about_holes_in_holes() {
    // A frame, alone on its layer and on that of the plates.
    let s = job_roles(Role::Cut);
    let mut bare = job();
    bare.retain(|o| o.layer != "FRAME" || o.handle == "F");
    let leave = role("FRAME", Role::LeaveOut);
    follow(
        &bare,
        &s,
        "The drawing's frame: set FRAME to Leave out.",
        leave,
        &JOB_PARTS,
    );
    let mut left = job_roles(Role::LeaveOut);
    let own = "move it to a layer of its own and leave that out";
    let same = job_with(|o| named(o, "F").layer = "OUTLINE".into());
    follow(&same, &left, own, to_layer("F", "X"), &JOB_PARTS);
    // A part in the opening of another.
    let plate = [
        rect("1", "CUT", [0.0, 0.0], 100.0, 60.0),
        rect("2", "CUT", [10.0, 10.0], 80.0, 40.0),
        circle("3", "CUT", [50.0, 30.0], 15.0),
    ];
    let cut = settings(&[("CUT", Role::Cut)]);
    let beside = |o: &mut Vec<Object>, _: &mut Settings| {
        named(o, "3").geometry = circle("3", "CUT", [250.0, 30.0], 15.0).geometry;
    };
    follow(&plate, &cut, "A part: move it out", beside, &["1 2", "3"]);
    let engraving = |o: &mut Vec<Object>, s: &mut Settings| {
        for h in ["2", "3"] {
            named(o, h).layer = "ENGRAVE".into();
        }
        s.roles.insert("ENGRAVE".into(), Role::Mark);
    };
    let words = "An engraving: move all of it to a layer of its own and set that to Mark";
    follow(&plate, &cut, words, engraving, &["1 2 3"]);
    // Countersinks on a layer of their own, and with everything on one.
    let mut sinks = vec![rect("1", "PLATE", [0.0, 0.0], 100.0, 60.0)];
    for i in 0..2 {
        let at = [40.0 * f64::from(i) + 30.0, 30.0];
        sinks.push(circle(&format!("S{i}"), "SINKS", at, 9.0));
        sinks.push(circle(&format!("H{i}"), "HOLES", at, 5.0));
    }
    let cuts = settings(&["PLATE", "SINKS", "HOLES"].map(|l| (l, Role::Cut)));
    let whole = ["1 S0 H0 S1 H1"];
    follow(
        &sinks,
        &cuts,
        "Countersinks or grooves: set SINKS to Mark",
        role("SINKS", Role::Mark),
        &whole,
    );
    for o in &mut sinks {
        o.layer = "CUT".into();
    }
    let apart = |o: &mut Vec<Object>, s: &mut Settings| {
        for h in ["S0", "S1"] {
            named(o, h).layer = "SINKS".into();
        }
        s.roles.insert("SINKS".into(), Role::Mark);
    };
    let words = "move circle S0 and circle S1 to a layer of its own and set that to Mark";
    follow(&sinks, &cut, words, apart, &whole);
    // A frame that is set to Mark, or not selected.
    left.roles.insert("FRAME".into(), Role::Mark);
    let leave = role("FRAME", Role::LeaveOut);
    follow(
        &job(),
        &left,
        "The drawing's frame: set FRAME to Leave out",
        &leave,
        &JOB_PARTS,
    );
    let open = job_with(|o| named(o, "F").selected = false);
    follow(
        &open,
        &left,
        "The drawing's frame: set FRAME to Leave out",
        &leave,
        &JOB_PARTS,
    );
}

#[test]
fn about_outlines_that_do_not_go_along() {
    let mut s = job_roles(Role::LeaveOut);
    s.roles.insert("OUTLINE".into(), Role::Mark);
    let cut = role("OUTLINE", Role::Cut);
    follow(&job(), &s, "set OUTLINE to Cut", cut, &JOB_PARTS);
    let open = job_with(|o| named(o, "A").selected = false);
    let s = job_roles(Role::LeaveOut);
    follow(&open, &s, "select it too", select("A"), &JOB_PARTS);
    // An outline among marks: as cuts those would become holes.
    let among = job_with(|o| named(o, "A").layer = "BEND".into());
    let away = to_layer("A", "OUTLINE");
    follow(
        &among,
        &s,
        "move it to a layer that is set to Cut",
        away,
        &JOB_PARTS,
    );
    // The insert alone, without the ring that it lies in.
    let insert = [
        unselected(circle("1", "CUT", [0.0, 0.0], 50.0)),
        unselected(circle("2", "CUT", [0.0, 0.0], 40.0)),
        circle("3", "CUT", [5.0, 5.0], 20.0),
    ];
    let cut = settings(&[("CUT", Role::Cut)]);
    let away = |o: &mut Vec<Object>, _: &mut Settings| {
        named(o, "3").geometry = circle("3", "CUT", [200.0, 5.0], 20.0).geometry;
    };
    follow(&insert, &cut, "move the parts out of it", away, &["3"]);
    // An earlier nest's sheet.
    let mut sheet = job();
    sheet.push(unselected(rect(
        "S",
        "NEST_SHEET",
        [-200.0, -200.0],
        2000.0,
        1000.0,
    )));
    let erase = |o: &mut Vec<Object>, _: &mut Settings| o.retain(|o| o.handle != "S");
    follow(&sheet, &s, "Erase that nest", erase, &JOB_PARTS);
}

#[test]
fn about_open_and_broken_outlines() {
    let s = job_roles(Role::LeaveOut);
    // Bend lines on a Cut layer of their own; their circle keeps the layer from closing alone.
    let mut bend = s.clone();
    bend.roles.insert("BEND".into(), Role::Cut);
    let mark = role("BEND", Role::Mark);
    follow(&job(), &bend, "set BEND to Mark", mark, &JOB_PARTS);
    // One among the outlines.
    let stray = job_with(|o| named(o, "B3").layer = "OUTLINE".into());
    let to_mark = |o: &mut Vec<Object>, _: &mut Settings| named(o, "B3").layer = "BEND".into();
    follow(
        &stray,
        &s,
        "move it to a layer of its own and set that to Mark",
        to_mark,
        &JOB_PARTS,
    );
    // Bend lines on the layer of a plate.
    let mixed = [
        rect("1", "MIX", [0.0, 0.0], 100.0, 60.0),
        line("2", "MIX", [20.0, 0.0], [20.0, 60.0]),
        line("3", "MIX", [40.0, 0.0], [40.0, 60.0]),
    ];
    assert_eq!(guess_roles(&mixed)["MIX"], Role::Cut);
    let apart = |o: &mut Vec<Object>, s: &mut Settings| {
        o[1..].iter_mut().for_each(|o| o.layer = "BEND".into());
        s.roles.insert("BEND".into(), Role::Mark);
    };
    let cut = settings(&[("MIX", Role::Cut)]);
    let words = "move it to a layer of its own and set that to Mark";
    follow(&mixed, &cut, words, apart, &["1 2 3"]);
    // A plate that doesn't close: nobody may be told to make a mark of it.
    let gap = job_with(|o| {
        named(o, "G").geometry = line("", "", [605.0, 300.0], [700.0, 300.0]).geometry;
    });
    let notices = parts_of(&gap, &s).unwrap_err();
    assert!(
        notices.iter().all(|n| !n.text.contains("Mark")),
        "{notices:#?}"
    );
    let close = |o: &mut Vec<Object>, _: &mut Settings| {
        named(o, "G").geometry = line("", "", [600.0, 300.0], [700.0, 300.0]).geometry;
    };
    follow(&gap, &s, "Close it", close, &JOB_PARTS);
    // A notch drawn over the edge of its plate.
    let notch =
        job_with(|o| named(o, "B2").geometry = rect("", "", [435.0, 60.0], 30.0, 20.0).geometry);
    let notices = parts_of(&notch, &s).unwrap_err();
    assert!(
        notices.iter().all(|n| !n.text.contains("ove them apart")),
        "{notices:#?}"
    );
    let one = |o: &mut Vec<Object>, _: &mut Settings| {
        let edge = [
            [300.0, 0.0],
            [450.0, 0.0],
            [450.0, 60.0],
            [435.0, 60.0],
            [435.0, 80.0],
            [450.0, 80.0],
            [450.0, 100.0],
            [300.0, 100.0],
        ];
        named(o, "B").geometry = polyline("", "", &edge, true).geometry;
        o.retain(|o| o.handle != "B2");
    };
    let parts = job_parts(|p| p[1] = "B B1 B3 B4".into());
    follow(
        &notch,
        &s,
        "redraw the two as one outline",
        one,
        &all(&parts),
    );
    // The same outline twice, as a whole and in lines.
    let twice = job_with(|o| {
        let c = [[300.0, 0.0], [450.0, 0.0], [450.0, 100.0], [300.0, 100.0]];
        for i in 0..4 {
            o.push(line(&format!("T{i}"), "OUTLINE", c[i], c[(i + 1) % 4]));
        }
    });
    let delete = |o: &mut Vec<Object>, _: &mut Settings| o.retain(|o| !o.handle.starts_with('T'));
    follow(&twice, &s, "Delete one of the two", delete, &JOB_PARTS);
    // A spike.
    let spike = job_with(|o| {
        let c = [
            [300.0, 300.0],
            [420.0, 300.0],
            [450.0, 300.0],
            [420.0, 300.0],
            [420.0, 380.0],
            [300.0, 380.0],
        ];
        named(o, "E").geometry = polyline("", "", &c, true).geometry;
    });
    let without = |o: &mut Vec<Object>, _: &mut Settings| {
        named(o, "E").geometry = rect("", "", [300.0, 300.0], 120.0, 80.0).geometry;
    };
    follow(&spike, &s, "Delete that piece", without, &JOB_PARTS);
    // An edge that two plates share, and a hole on the edge of its plate.
    let shared = [
        line("1", "CUT", [40.0, 0.0], [0.0, 0.0]),
        line("2", "CUT", [0.0, 0.0], [0.0, 30.0]),
        line("3", "CUT", [0.0, 30.0], [40.0, 30.0]),
        line("4", "CUT", [40.0, 0.0], [40.0, 30.0]),
        line("5", "CUT", [40.0, 0.0], [90.0, 0.0]),
        line("6", "CUT", [90.0, 0.0], [90.0, 30.0]),
        line("7", "CUT", [90.0, 30.0], [40.0, 30.0]),
    ];
    let cut = settings(&[("CUT", Role::Cut)]);
    let whole = |o: &mut Vec<Object>, _: &mut Settings| {
        *o = vec![
            rect("8", "CUT", [0.0, 0.0], 40.0, 30.0),
            rect("9", "CUT", [40.0, 0.0], 50.0, 30.0),
        ];
    };
    follow(
        &shared,
        &cut,
        "Draw each part's outline whole and by itself",
        whole,
        &["8", "9"],
    );
    let edge =
        job_with(|o| named(o, "B2").geometry = rect("", "", [420.0, 60.0], 30.0, 20.0).geometry);
    let inside = |o: &mut Vec<Object>, _: &mut Settings| {
        named(o, "B2").geometry = rect("", "", [410.0, 60.0], 30.0, 20.0).geometry;
    };
    follow(&edge, &s, "move the hole inwards", inside, &JOB_PARTS);
}

#[test]
fn about_things_inside_a_part() {
    let s = job_roles(Role::LeaveOut);
    // Not selected: select it, or leave out that one alone, never its whole layer with others on it.
    let hole = job_with(|o| named(o, "A1").selected = false);
    follow(&hole, &s, "Select it too", select("A1"), &JOB_PARTS);
    let less = job_parts(|p| p[0] = "A A2 A3".into());
    follow(
        &hole,
        &s,
        "move it to a layer of its own and leave that out",
        to_layer("A1", "X"),
        &all(&less),
    );
    let alone = job_with(|o| {
        let mut axis = unselected(line("X", "AXIS", [310.0, 10.0], [310.0, 90.0]));
        o.push(axis.clone());
        (axis.handle, axis.geometry) = (
            "Y".into(),
            line("", "", [900.0, 0.0], [950.0, 0.0]).geometry,
        );
        o.push(axis);
    });
    follow(
        &alone,
        &s,
        "set AXIS to Leave out",
        role("AXIS", Role::LeaveOut),
        &JOB_PARTS,
    );
    // A bend line that is too long: its layer has others, which the parts need.
    let long = job_with(|o| {
        named(o, "B3").geometry = line("", "", [370.0, 0.0], [370.0, 120.0]).geometry;
    });
    let trim = |o: &mut Vec<Object>, _: &mut Settings| {
        named(o, "B3").geometry = line("", "", [370.0, 0.0], [370.0, 100.0]).geometry;
    };
    follow(&long, &s, "Trim it", trim, &JOB_PARTS);
    let less = job_parts(|p| p[1] = "B B1 B2 B4".into());
    follow(
        &long,
        &s,
        "move it to a layer of its own and leave that out",
        to_layer("B3", "X"),
        &all(&less),
    );
    // A block, and one that may lie anywhere.
    for bounds in [Some([310.0, 60.0, 330.0, 80.0]), None] {
        let block = job_with(|o| o.push(object("X", "HOLES", unsupported("block", bounds, true))));
        let explode = |o: &mut Vec<Object>, _: &mut Settings| {
            named(o, "X").geometry = circle("", "", [320.0, 70.0], 10.0).geometry;
        };
        let more = job_parts(|p| p[1] = "B B1 B2 B3 B4 X".into());
        follow(&block, &s, "Explode", explode, &all(&more));
        if bounds.is_some() {
            let own = "move it to a layer of its own and leave that out";
            follow(&block, &s, own, to_layer("X", "Y"), &JOB_PARTS);
        } else {
            let erase = |o: &mut Vec<Object>, _: &mut Settings| o.retain(|o| o.handle != "X");
            follow(&block, &s, "or erase it", erase, &JOB_PARTS);
        }
    }
    // On a layer of an earlier nest.
    let old = job_with(|o| named(o, "A1").layer = "NEST_HOLES".into());
    follow(
        &old,
        &s,
        "Move it to another layer",
        to_layer("A1", "HOLES"),
        &JOB_PARTS,
    );
}

/// Every refusal names layers, and five handles at most.
#[test]
fn refusals_can_be_found_in_the_drawing() {
    let mut objects = vec![rect("P", "CUT", [0.0, 0.0], 200.0, 60.0)];
    for i in 0..11 {
        let at = [15.0 + 15.0 * f64::from(i), 30.0];
        objects.push(unselected(circle(&format!("H{i}"), "HOLES", at, 5.0)));
    }
    let s = settings(&[("CUT", Role::Cut), ("HOLES", Role::Cut)]);
    let notices = parts_of(&objects, &s).unwrap_err();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].handles.len(), 11);
    let text = &notices[0].text;
    assert!(
        text.contains("circle H0, circle H1 and 9 more on layer HOLES"),
        "{text}"
    );
    assert!(!text.contains("H2"), "{text}");
}
