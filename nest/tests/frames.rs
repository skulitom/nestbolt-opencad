//! Outlines in outlines: frames, signs, countersinks, grooves. They look alike, so the person is
//! asked, and holes never come loose from their plates.
mod common;
use common::*;
use nest::*;

fn guessed(objects: &[Object]) -> Settings {
    let mut s = settings(&[]);
    (s.roles, s.sheet) = (guess_roles(objects), [2000.0, 1000.0]);
    s
}

fn chosen(mut s: Settings, roles: &[(&str, Role)]) -> Settings {
    s.roles
        .extend(roles.iter().map(|(l, r)| (l.to_string(), *r)));
    s
}

/// The one refusal, with these words in it.
fn asks(objects: &[Object], s: &Settings, words: &[&str]) -> Vec<Notice> {
    let notices = parts_of(objects, s).expect_err("nobody was asked");
    let text: String = notices.iter().map(|n| format!("{}\n", n.text)).collect();
    for word in words {
        assert!(text.contains(word), "{word}:\n{text}");
    }
    notices
}

fn nests(objects: &[Object], s: &Settings, parts: &[&str]) {
    assert_eq!(
        parts_of(objects, s).unwrap_or_else(|n| panic!("{n:#?}")),
        parts
    );
}

/// The letters B and A, their inner outlines too.
fn letters(layer: &str) -> Vec<Object> {
    let at = |x: f64, points: &[P]| {
        points
            .iter()
            .map(|p| [p[0] + x, p[1] + 25.0])
            .collect::<Vec<_>>()
    };
    let b = [
        [0.0, 0.0],
        [30.0, 0.0],
        [36.0, 8.0],
        [36.0, 20.0],
        [30.0, 25.0],
        [36.0, 30.0],
        [36.0, 42.0],
        [30.0, 50.0],
        [0.0, 50.0],
    ];
    let a = [
        [0.0, 0.0],
        [8.0, 0.0],
        [12.0, 14.0],
        [28.0, 14.0],
        [32.0, 0.0],
        [40.0, 0.0],
        [24.0, 50.0],
        [16.0, 50.0],
    ];
    vec![
        polyline("B", layer, &at(20.0, &b), true),
        rect("B1", layer, [30.0, 33.0], 16.0, 12.0),
        rect("B2", layer, [30.0, 55.0], 16.0, 12.0),
        polyline("A", layer, &at(80.0, &a), true),
        polyline(
            "A1",
            layer,
            &at(80.0, &[[14.0, 22.0], [26.0, 22.0], [20.0, 42.0]]),
            true,
        ),
    ]
}

#[test]
fn a_sign_is_asked_about() {
    for plate in [
        rect("P", "PLATE", [0.0, 0.0], 200.0, 100.0),
        circle("P", "PLATE", [100.0, 50.0], 120.0),
    ] {
        let screws = (0..2).map(|i| {
            circle(
                &format!("H{i}"),
                "HOLES",
                [8.0 + 184.0 * f64::from(i), 50.0],
                3.0,
            )
        });
        let sign = [vec![plate], letters("LETTERS"), screws.collect()].concat();
        let s = guessed(&sign);
        let says = "The outline on layer PLATE goes round 4 others. The drawing's frame: choose Leave out. A plate with holes: choose Cut.";
        assert_eq!(asks(&sign, &s, &[says])[0].handles, ["P"]);
        // The letters may be holes as well as an engraving; the holes are named.
        let plate = chosen(s.clone(), &[("PLATE", Role::Cut)]);
        let says = "Shapes on layer LETTERS lie inside others. Parts or holes: choose Cut. Pockets or engravings: choose Mark.";
        assert_eq!(asks(&sign, &plate, &[says]).len(), 1);
        let cut = chosen(plate, &[("LETTERS", Role::Cut)]);
        let deep = asks(
            &sign,
            &cut,
            &["lie inside a hole", "An engraving", "LETTERS"],
        );
        assert_eq!(deep[0].handles, ["B1", "B2", "A1"]);
        let engraved = chosen(cut, &[("LETTERS", Role::Mark)]);
        nests(&sign, &engraved, &["P B B1 B2 A A1 H0 H1"]);
    }
}

#[test]
fn a_seal_groove_is_asked_about() {
    let mut cover = vec![
        rect("P", "0", [0.0, 0.0], 300.0, 200.0),
        rect("G", "GROOVE", [30.0, 30.0], 240.0, 140.0),
        text("T", "0", [0.0, -30.0]),
    ];
    for (i, at) in [[80.0, 90.0], [220.0, 90.0], [12.0, 12.0]]
        .into_iter()
        .enumerate()
    {
        cover.push(circle(&format!("H{i}"), "HOLES", at, 4.0));
    }
    let s = guessed(&cover);
    // Neither the plate nor the groove round two of the holes can be told from a frame.
    let asked = asks(
        &cover,
        &s,
        &[
            "layer 0 goes round 2 others",
            "layer GROOVE goes round 2 others",
            "grooves",
        ],
    );
    assert_eq!(asked.len(), 2);
    let both = chosen(s.clone(), &[("0", Role::Cut), ("GROOVE", Role::Cut)]);
    assert_eq!(
        asks(&cover, &both, &["set GROOVE to Mark"])[0].handles,
        ["H0", "H1"]
    );
    nests(
        &cover,
        &chosen(both, &[("GROOVE", Role::Mark)]),
        &["P G H0 H1 H2"],
    );
}

#[test]
fn countersinks_are_asked_about() {
    let corners = [
        [0.0, 0.0],
        [200.0, 0.0],
        [200.0, 60.0],
        [60.0, 60.0],
        [60.0, 160.0],
        [0.0, 160.0],
    ];
    let bracket = |[plate, holes, sinks]: [&str; 3]| {
        let mut objects = vec![polyline("L", plate, &corners, true)];
        for (i, at) in [[30.0, 130.0], [170.0, 30.0]].into_iter().enumerate() {
            objects.push(circle(&format!("H{i}"), holes, at, 5.0));
            objects.push(circle(&format!("S{i}"), sinks, at, 10.0));
        }
        objects
    };
    let one = bracket(["0", "0", "0"]);
    let deep = asks(
        &one,
        &guessed(&one),
        &[
            "Circle H0 and circle H1 on layer 0 lie inside a hole",
            "move circle S0 and circle S1 to a layer of its own and set that to Mark",
        ],
    );
    assert_eq!(deep[0].handles, ["H0", "H1"]);
    let three = bracket(["PLATE", "HOLES", "SINKS"]);
    let s = guessed(&three);
    asks(
        &three,
        &s,
        &[
            "layer PLATE goes round 2 others",
            "layer SINKS go round 2 others",
        ],
    );
    let cut = chosen(s, &[("PLATE", Role::Cut), ("SINKS", Role::Cut)]);
    asks(&three, &cut, &["set SINKS to Mark"]);
    nests(
        &three,
        &chosen(cut, &[("SINKS", Role::Mark)]),
        &["L H0 S0 H1 S1"],
    );
    // A flange with a counterbore.
    let flange = [50.0, 20.0, 10.0].map(|r| circle(&format!("{r}"), "0", [0.0, 0.0], r));
    asks(&flange, &guessed(&flange), &["Circle 10", "circle 20"]);
}

#[test]
fn bend_lines_that_meet_are_asked_about() {
    let corners = [
        [30.0, 0.0],
        [230.0, 0.0],
        [230.0, 30.0],
        [260.0, 30.0],
        [260.0, 130.0],
        [230.0, 130.0],
        [230.0, 160.0],
        [30.0, 160.0],
        [30.0, 130.0],
        [0.0, 130.0],
        [0.0, 30.0],
        [30.0, 30.0],
    ];
    let tray = |layer: &str, off: f64, hole: bool| {
        let (a, b, c, d) = (30.0 + off, 230.0 - off, 30.0 + off, 130.0 - off);
        let ring = [[a, c], [b, c], [b, d], [a, d]];
        let mut objects = vec![polyline("P", "CUT", &corners, true)];
        objects.extend((0..4).map(|i| line(&format!("B{i}"), layer, ring[i], ring[(i + 1) % 4])));
        objects.extend(hole.then(|| circle("H", "CUT", [100.0, 80.0], 10.0)));
        objects
    };
    for layer in ["X", "KNICK"] {
        for off in [0.0, 1.0] {
            for hole in [false, true] {
                let objects = tray(layer, off, hole);
                let s = guessed(&objects);
                assert!(!s.roles.contains_key(layer), "{layer} {off} {hole}");
                let asked = asks(&objects, &s, &[&format!("layer {layer}"), "choose Mark"]);
                let all = ["B0", "B1", "B2", "B3"];
                assert!(asked.iter().any(|n| n.handles == all), "{asked:?}");
                let right = chosen(s, &[("CUT", Role::Cut), (layer, Role::Mark)]);
                let whole = if hole {
                    "P B0 B1 B2 B3 H"
                } else {
                    "P B0 B1 B2 B3"
                };
                nests(&objects, &right, &[whole]);
            }
        }
    }
    // By their name they are marks, but the plate that goes round them is still asked about.
    for layer in ["BEND", "Fold lines", "BIEGELINIEN", "KANT"] {
        let objects = tray(layer, 1.0, false);
        assert_eq!(guess_roles(&objects).get(layer), Some(&Role::Mark));
    }
    // On the plate's own layer among other open lines.
    let mut own = tray("CUT", 1.0, false);
    own.push(line("X", "CUT", [40.0, 80.0], [90.0, 80.0]));
    assert!(!guess_roles(&own).contains_key("CUT"));
}

#[test]
fn a_frame_is_asked_about_whatever_is_in_it() {
    let plates = |layer: &str, hole: bool| -> Vec<Object> {
        let plate = |i: i32| {
            let x = 20.0 + 95.0 * f64::from(i);
            let mut own = vec![rect(&format!("P{i}"), layer, [x, 60.0], 80.0, 100.0)];
            own.extend(hole.then(|| circle(&format!("H{i}"), layer, [x + 20.0, 90.0], 5.0)));
            own
        };
        (0..4).flat_map(plate).collect()
    };
    let c = [[0.0, 0.0], [420.0, 0.0], [420.0, 297.0], [0.0, 297.0]];
    let frame = |layer: &str| vec![polyline("F", layer, &c, true)];
    let lines = |layer: &str| -> Vec<Object> {
        (0..4)
            .map(|i| line(&format!("F{i}"), layer, c[i], c[(i + 1) % 4]))
            .collect()
    };
    // With a title block whose lines share corners with it.
    let block = |layer: &str| {
        let mut all = lines(layer);
        all[0] = line("F0", layer, c[0], [240.0, 0.0]);
        all.push(line("F4", layer, [240.0, 0.0], c[1]));
        all.push(line("T1", layer, [240.0, 0.0], [240.0, 40.0]));
        all.push(line("T2", layer, [240.0, 40.0], [420.0, 40.0]));
        all
    };
    for layer in ["FRAME", "BORDER", "0"] {
        for hole in [false, true] {
            for f in [frame(layer), lines(layer), block(layer)] {
                let objects = [f, plates("CUT", hole)].concat();
                let s = guessed(&objects);
                assert_eq!(s.roles.keys().collect::<Vec<_>>(), ["CUT"]);
                let says = format!(
                    "The outline on layer {layer} goes round 4 others. The drawing's frame: choose Leave out"
                );
                asks(&objects, &s, &[&says]);
                let left = chosen(s, &[(layer, Role::LeaveOut)]);
                let whole = ["P0 H0", "P1 H1", "P2 H2", "P3 H3"];
                let bare = ["P0", "P1", "P2", "P3"];
                nests(&objects, &left, if hole { &whole } else { &bare });
                let p = prepare(&objects, &left).unwrap_or_else(|n| panic!("{n:?}"));
                let warning =
                    format!("4 parts lie inside an outline on layer {layer} that is left out.");
                assert_eq!(p.warnings[0].text, warning);
            }
        }
    }
    // Chosen as Cut it is obeyed, but no hole in a hole is a part.
    let objects = [frame("FRAME"), plates("CUT", true)].concat();
    let cut = chosen(guessed(&objects), &[("FRAME", Role::Cut)]);
    let n = asks(
        &objects,
        &cut,
        &["The drawing's frame: set FRAME to Leave out."],
    );
    assert_eq!(n[0].handles, ["H0", "H1", "H2", "H3"]);
    // On one layer nobody can tell plain plates from openings: it is said what they were taken for.
    let one = [frame("0"), plates("0", false)].concat();
    let p = prepare(&one, &guessed(&one)).unwrap_or_else(|n| panic!("{n:?}"));
    assert_eq!(
        p.understood,
        "1 part, 4 holes, 0 marks. Largest part 420 x 297 mm with 4 holes."
    );
    let one = [frame("0"), plates("0", true)].concat();
    asks(
        &one,
        &guessed(&one),
        &["move it to a layer of its own and leave that out"],
    );
    // Washers.
    let mut washers = frame("FRAME");
    for i in 0..3 {
        let at = [70.0 + 130.0 * f64::from(i), 150.0];
        washers.push(circle(&format!("O{i}"), "OUTER", at, 50.0));
        washers.push(circle(&format!("I{i}"), "INNER", at, 40.0));
    }
    let s = guessed(&washers);
    asks(
        &washers,
        &s,
        &[
            "layer FRAME goes round 3 others",
            "layer OUTER go round 3 others",
        ],
    );
    let right = chosen(s, &[("FRAME", Role::LeaveOut), ("OUTER", Role::Cut)]);
    nests(&washers, &right, &["O0 I0", "O1 I1", "O2 I2"]);
}

#[test]
fn the_refusal_about_a_hole_in_a_hole_comes_before_any_other() {
    let s = job_roles(Role::Cut);
    let mut faulty = job();
    faulty.push(line("X1", "OUTLINE", [800.0, 0.0], [900.0, 50.0]));
    faulty.push(line("X2", "NUMBERS", [10.0, 90.0], [10.0, 150.0]));
    faulty.push(object("X3", "HOLES", unsupported("block", None, true)));
    faulty.push(line("X4", "OUTLINE", [700.0, 300.0], [720.0, 280.0]));
    named(&mut faulty, "A1").selected = false;
    for objects in [job(), faulty] {
        let notices = asks(&objects, &s, &["inside a hole", "set FRAME to Leave out"]);
        assert_eq!(notices.len(), 1);
    }
}

/// Whatever the layers are set to: it is refused, or every part has its plate's outline.
#[test]
fn no_choice_of_roles_cuts_holes_without_their_plates() {
    let layers = ["OUTLINE", "HOLES", "BEND", "NUMBERS", "FRAME"];
    let roles = [Role::Cut, Role::Mark, Role::LeaveOut];
    let objects = job();
    let mut right = 0;
    for choice in 0..3_usize.pow(5) {
        let mut s = job_roles(Role::Cut);
        for (i, layer) in layers.iter().enumerate() {
            let role = roles[choice / 3_usize.pow(i as u32) % 3];
            s.roles.insert(layer.to_string(), role);
        }
        let Ok(parts) = parts_of(&objects, &s) else {
            continue;
        };
        let whole = |part: &String| {
            let handles: Vec<&str> = part.split(' ').collect();
            // The frame as the one large part, with all that lies in it.
            parts.len() == 1 && handles.contains(&"F")
                || JOB_PARTS.iter().any(|p| {
                    let own: Vec<&str> = p.split(' ').collect();
                    let stays = |h: &&str| {
                        let layer = &objects.iter().find(|o| o.handle == **h).unwrap().layer;
                        s.roles[layer] == Role::LeaveOut
                    };
                    handles[0] == own[0]
                        && own.iter().all(|h| handles.contains(h) || stays(h))
                        && handles.iter().all(|h| own.contains(h))
                })
        };
        assert!(parts.iter().all(whole), "{:?}: {parts:#?}", s.roles);
        right += usize::from(parts == JOB_PARTS);
    }
    // Holes and numbers go along as marks as well as they do as cuts.
    assert_eq!(right, 4);
}

#[test]
fn a_workshops_drawing_asks_about_three_layers() {
    let objects = job();
    let roles = guess_roles(&objects);
    let sure = [("HOLES", Role::Cut), ("NUMBERS", Role::Mark)];
    assert_eq!(
        roles.into_iter().collect::<Vec<_>>(),
        sure.map(|(l, r)| (l.to_string(), r))
    );
    let s = guessed(&objects);
    let asked = asks(
        &objects,
        &s,
        &[
            "layer BEND goes round 1 other.",
            "layer FRAME goes round 6 others",
            "layer OUTLINE go round 8 others",
        ],
    );
    assert_eq!(asked.len(), 3);
    nests(
        &objects,
        &chosen(
            s,
            &[
                ("BEND", Role::Mark),
                ("FRAME", Role::LeaveOut),
                ("OUTLINE", Role::Cut),
            ],
        ),
        &JOB_PARTS,
    );
}

#[test]
fn an_outline_that_is_not_cut_does_not_let_its_holes_go() {
    let refusal = |objects: &[Object], s: &Settings| {
        let notices = parts_of(objects, s).expect_err("loose holes");
        assert_eq!(notices.len(), 1, "{notices:#?}");
        notices[0].clone()
    };
    let mut s = job_roles(Role::LeaveOut);
    s.roles.insert("OUTLINE".into(), Role::Mark);
    let n = refusal(&job(), &s);
    assert!(n.text.contains("set OUTLINE to Cut"), "{n:?}");
    assert!(n.handles.contains(&"A".to_string()) && n.handles.contains(&"G3".to_string()));
    // One plate with rounded corners, not quite closed, on a Mark layer.
    let mut plate: Vec<Object> = job()
        .into_iter()
        .filter(|o| o.handle.starts_with('A'))
        .collect();
    refusal(&plate, &s);
    if let Geometry::Polyline { vertices, closed } = &mut plate[0].geometry {
        (vertices[0][1], *closed) = (1.0, false);
        vertices.push([0.0, 3.0, 0.0, 0.0, 0.0]);
    }
    refusal(&plate, &s);
    // A frame that is set to Mark or not selected is asked about too.
    let n = refusal(&job(), &job_roles(Role::Mark));
    assert!(n.text.contains("set FRAME to Leave out"), "{n:?}");
    let mut open = job();
    for o in open.iter_mut().filter(|o| o.layer == "FRAME") {
        o.selected = false;
    }
    let n = refusal(&open, &job_roles(Role::Mark));
    assert!(n.text.contains("set FRAME to Leave out"), "{n:?}");
    // Left out it is allowed, and said in words.
    for objects in [job(), open] {
        let left = job_roles(Role::LeaveOut);
        nests(&objects, &left, &JOB_PARTS);
        let prepared = prepare(&objects, &left).unwrap_or_else(|n| panic!("{n:?}"));
        let says = "6 parts lie inside an outline on layer FRAME that is left out.";
        assert_eq!(prepared.warnings.len(), 1);
        assert_eq!(
            (
                prepared.warnings[0].text.as_str(),
                &prepared.warnings[0].handles[..]
            ),
            (says, &["F".to_string()][..])
        );
    }
}
