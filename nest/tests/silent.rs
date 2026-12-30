//! Whatever a layer is called: no outline and no hole stays behind without a word.
mod common;
use common::*;
use nest::*;
use std::collections::BTreeMap;

const LIKE_DIMENSIONS: [&str; 12] = [
    "COTE",
    "COTE GAUCHE",
    "COTE_DROIT",
    "COTES",
    "QUOTE 1234",
    "Masse",
    "WYMIAR ZEWNETRZNY",
    "KONTUR OHNE BEMASSUNG",
    "NO DIM",
    "CONTOUR SANS COTES",
    "OUTER DIMENSION",
    "Dimension Lumber",
];

/// Four lines, `gap` away from each corner.
fn four(name: &str, layer: &str, [x, y]: P, w: f64, h: f64, gap: f64) -> Vec<Object> {
    let ends = [
        ([x + gap, y], [x + w - gap, y]),
        ([x + w, y + gap], [x + w, y + h - gap]),
        ([x + w - gap, y + h], [x + gap, y + h]),
        ([x, y + h - gap], [x, y + gap]),
    ];
    let side = |(i, (a, b)): (usize, (P, P))| line(&format!("{name}{i}"), layer, a, b);
    ends.into_iter().enumerate().map(side).collect()
}

/// A plate of four lines with two holes, and a sound one.
fn panel(layer: &str, gap: f64) -> Vec<Object> {
    let mut objects = four("L", layer, [0.0, 0.0], 200.0, 120.0, gap);
    objects.push(circle("H0", "HOLES", [40.0, 40.0], 8.0));
    objects.push(circle("H1", "HOLES", [150.0, 70.0], 8.0));
    objects.push(rect("S", "CUT", [300.0, 0.0], 90.0, 60.0));
    objects
}

fn guessed(objects: &[Object]) -> Settings {
    let mut s = settings(&[]);
    let chosen: Vec<Object> = objects.iter().filter(|o| o.selected).cloned().collect();
    (s.roles, s.sheet) = (guess_roles(&chosen), [2000.0, 1200.0]);
    s
}

fn understood(objects: &[Object], s: &Settings) -> String {
    prepare(objects, s)
        .unwrap_or_else(|n| panic!("{n:#?}"))
        .understood
}

#[test]
fn a_plate_called_like_dimensions_is_a_plate() {
    for name in LIKE_DIMENSIONS {
        let mut objects = panel(name, 0.0);
        let q = proposals(&objects)[name].role.clone().unwrap_err();
        assert_eq!(
            (q.reason.as_str(), q.outlines.len()),
            ("Goes round 2 others.", 4),
            "{name}"
        );
        assert!(
            q.text
                .contains("Dimensions or the drawing's frame: choose Leave out."),
            "{}",
            q.text
        );
        // As a cut it is one, as a mark or not selected it stops the nest, left out it is told.
        let mut s = guessed(&objects);
        s.roles.insert(name.into(), Role::Cut);
        assert_eq!(
            parts_of(&objects, &s).unwrap(),
            ["L0 L1 L2 L3 H0 H1", "S"],
            "{name}"
        );
        s.roles.insert(name.into(), Role::Mark);
        let stops = |objects: &[Object], s: &Settings| parts_of(objects, s).unwrap_err()[0].clone();
        let text = stops(&objects, &s).text;
        assert!(
            text.starts_with("2 parts lie inside ")
                && text.contains(&format!(
                    "Dimensions or the drawing's frame: set {name} to Leave out."
                )),
            "{text}"
        );
        s.roles.insert(name.into(), Role::LeaveOut);
        assert!(understood(&objects, &s).ends_with(&format!(
            "2 parts lie inside an outline on layer {name} that is left out."
        )));
        objects[..4].iter_mut().for_each(|o| o.selected = false);
        let s = guessed(&objects);
        assert!(
            stops(&objects, &s).text.contains("(not selected)"),
            "{name}"
        );
    }
}

#[test]
fn what_is_taken_for_dimensions_is_told() {
    for name in LIKE_DIMENSIONS {
        for gap in [0.025, 1.5, 10.0] {
            let mut objects = panel(name, gap);
            for selected in [true, false] {
                objects[..4].iter_mut().for_each(|o| o.selected = selected);
                let mut s = guessed(&objects);
                assert_eq!(
                    s.roles.get(name),
                    selected.then_some(&Role::Mark),
                    "{name} {gap}"
                );
                let says = format!(
                    "2 parts lie inside lines on layer {name}, which are taken for dimensions."
                );
                assert!(
                    understood(&objects, &s).ends_with(&says),
                    "{}",
                    understood(&objects, &s)
                );
                // One sentence is enough where the person leaves them out.
                s.roles.insert(name.into(), Role::LeaveOut);
                let says = format!(
                    "with 0 holes. 2 parts lie inside lines on layer {name} that are left out."
                );
                assert!(
                    understood(&objects, &s).ends_with(&says),
                    "{}",
                    understood(&objects, &s)
                );
                // Set to Cut they are no dimensions, and no advice leads to a mark.
                if selected {
                    s.roles.insert(name.into(), Role::Cut);
                    let text = &parts_of(&objects, &s).unwrap_err()[0].text;
                    assert!(!text.contains("Mark"), "{text}");
                }
            }
        }
    }
}

/// Holes of lines and arcs that the person leaves out.
#[test]
fn holes_that_stay_behind_are_told() {
    for name in ["X", "DIM", "COTE TROUS", "MASSE"] {
        for gap in [0.0, 0.5, 2.0] {
            let mut objects = vec![rect("P", "CUT", [0.0, 0.0], 400.0, 200.0)];
            objects.push(arc("A0", name, [60.0, 60.0], 15.0, gap, 180.0 - gap));
            objects.push(arc(
                "A1",
                name,
                [60.0, 60.0],
                15.0,
                180.0 + gap,
                360.0 - gap,
            ));
            objects.extend(four("L", name, [200.0, 60.0], 80.0, 60.0, gap));
            let s = settings(&[("CUT", Role::Cut), (name, Role::LeaveOut)]);
            let says = format!("2 outlines inside your parts are left out (layer {name}).");
            assert!(
                understood(&objects, &s).ends_with(&says),
                "{gap}: {}",
                understood(&objects, &s)
            );
        }
    }
}

/// Frame and plates on one layer, left out: ends that all but meet are those of a plate.
#[test]
fn plates_are_not_left_out_with_their_frame() {
    for gap in [0.0, 0.01, 0.04] {
        for frame in ["0", "FRAME"] {
            let mut objects = vec![rect("F", frame, [-60.0, -60.0], 900.0, 500.0)];
            for i in 0..3 {
                let x = 250.0 * f64::from(i);
                objects.extend(four(&format!("P{i}"), "0", [x, 0.0], 200.0, 120.0, gap));
                objects.push(circle(&format!("H{i}"), "HOLES", [x + 40.0, 40.0], 8.0));
                objects.push(circle(&format!("I{i}"), "HOLES", [x + 150.0, 70.0], 8.0));
            }
            let s = settings(&[
                ("0", Role::LeaveOut),
                ("FRAME", Role::LeaveOut),
                ("HOLES", Role::Cut),
            ]);
            let text = &parts_of(&objects, &s).expect_err("discs")[0].text;
            let says = match frame {
                "0" => "Layer 0 holds the frame and also 3 outlines of your parts.",
                _ => "Layer 0 is left out and holds 3 outlines of your parts. Set 0 to Cut.",
            };
            assert!(text.starts_with(says), "{gap}: {text}");
        }
    }
}

/// The dimension below a plate and to its left, with arrows of three lines or a polyline, and the
/// number in a box: `on` moves them, from beside the plate to its edge and onto it.
fn dimensioned(layer: &str, lines: bool, on: f64) -> Vec<Object> {
    let mut objects = vec![
        rect("P", "CUT", [0.0, 0.0], 200.0, 120.0),
        circle("H", "HOLES", [150.0, 80.0], 8.0),
        rect("Q", "CUT", [300.0, 0.0], 90.0, 60.0),
        line("D0", layer, [6.0, on - 20.0], [194.0, on - 20.0]),
        line("D1", layer, [on - 20.0, 6.0], [on - 20.0, 114.0]),
        text("D2", layer, [90.0, on - 30.0]),
    ];
    let y = on - 20.0;
    let mut closed = vec![
        // The line ends in the middle of an arrow's base, or at its tip.
        vec![[0.0, y], [6.0, y - 1.5], [6.0, y + 1.5]],
        vec![[200.0, y], [194.0, y + 1.5], [194.0, y - 1.5]],
        vec![[y, 6.0], [y - 1.5, 0.0], [y + 1.5, 0.0]],
        vec![
            [85.0, y - 12.0],
            [115.0, y - 12.0],
            [115.0, y - 2.0],
            [85.0, y - 2.0],
        ],
    ];
    if on > 20.0 {
        closed
            .iter_mut()
            .flatten()
            .for_each(|p| *p = [p[0].clamp(3.0, 197.0), p[1]]);
    }
    for (n, ring) in closed.into_iter().enumerate() {
        if !lines {
            objects.push(polyline(&format!("T{n}"), layer, &ring, true));
            continue;
        }
        for k in 0..ring.len() {
            let end = ring[(k + 1) % ring.len()];
            objects.push(line(&format!("T{n}{k}"), layer, ring[k], end));
        }
    }
    objects
}

/// Arrows and boxes close like outlines. Beside a plate, at its edge and on it they are asked
/// about no more than the lines, and neither they nor the lines stop the nest.
#[test]
fn arrows_and_boxes_are_dimensions() {
    for (on, place) in [
        (0.0, "beside"),
        (18.5, "touching"),
        (25.0, "box over the edge"),
        (40.0, "on it"),
    ] {
        for lines in [true, false] {
            let objects = dimensioned("DIM", lines, on);
            assert_eq!(proposals(&objects)["DIM"].role, Ok(Role::Mark), "{place}");
            let mut s = guessed(&objects);
            s.roles
                .extend([("CUT".into(), Role::Cut), ("HOLES".into(), Role::Cut)]);
            if place == "box over the edge" {
                // As every line of a mark that leaves the part.
                let text = &parts_of(&objects, &s).unwrap_err()[0].text;
                assert!(text.contains("partly on it and partly outside"), "{text}");
            } else {
                let parts =
                    parts_of(&objects, &s).unwrap_or_else(|n| panic!("{place} {lines}: {n:?}"));
                assert_eq!(parts.len(), 2);
                assert!(parts[0].starts_with("P H"), "{parts:?}");
            }
            s.roles.insert("DIM".into(), Role::LeaveOut);
            assert_eq!(parts_of(&objects, &s).unwrap(), ["P H", "Q"], "{place}");
            let mut others = objects;
            others
                .iter_mut()
                .filter(|o| o.layer == "DIM")
                .for_each(|o| o.selected = false);
            assert_eq!(parts_of(&others, &s).unwrap(), ["P H", "Q"], "{place}");
        }
    }
}

/// Holes on the dimensions' own layer are not taken for arrows, but asked about.
#[test]
fn holes_among_dimensions_are_asked_about() {
    for hole in 0..3 {
        let mut objects = dimensioned("COTES", true, 0.0);
        objects.extend(match hole {
            0 => vec![circle("X", "COTES", [60.0, 60.0], 8.0)],
            1 => vec![rect("X", "COTES", [60.0, 60.0], 12.0, 12.0)],
            _ => four("X", "COTES", [60.0, 60.0], 12.0, 12.0, 0.0),
        });
        let q = proposals(&objects)["COTES"].role.clone().unwrap_err();
        let reasons = ["Holes or pockets?", "Its lines close to a ring."];
        assert_eq!(q.reason, reasons[hole / 2]);
        assert!(q.outlines.iter().all(|h| h.starts_with('X')), "{q:?}");
        // With a number in it, it is a box.
        objects.push(text("Y", "0", [62.0, 62.0]));
        assert_eq!(proposals(&objects)["COTES"].role, Ok(Role::Mark));
    }
}

/// Two rows of dimensions below a plate and to its left, all their ends meeting at its corners: a
/// net, and the box round it holds the plate.
#[test]
fn dimensions_whose_ends_meet_go_round_nothing() {
    let mut objects = vec![
        rect("P", "CUT", [0.0, 0.0], 200.0, 100.0),
        circle("H", "HOLES", [60.0, 40.0], 8.0),
    ];
    for (n, away) in [-10.0, -20.0].into_iter().enumerate() {
        let lines = [
            ([0.0, 0.0], [0.0, away]),
            ([0.0, away], [200.0, away]),
            ([200.0, away], [200.0, 0.0]),
            ([0.0, 0.0], [away, 0.0]),
            ([away, 0.0], [away, 100.0]),
            ([away, 100.0], [0.0, 100.0]),
        ];
        for (k, (a, b)) in lines.into_iter().enumerate() {
            objects.push(line(&format!("D{n}{k}"), "DIM", a, b));
        }
    }
    assert_eq!(proposals(&objects)["DIM"].role, Ok(Role::Mark));
    let s = settings(&[
        ("CUT", Role::Cut),
        ("HOLES", Role::Cut),
        ("DIM", Role::Mark),
    ]);
    let said = understood(&objects, &s);
    assert!(said.ends_with("with 1 hole."), "{said}");
}

/// The frame on the dimensions' layer may be left out with them, arrows and numbers too.
#[test]
fn a_frame_among_dimensions_may_be_left_out() {
    let mut objects = dimensioned("DIM", true, 40.0);
    objects.push(rect("F", "DIM", [-60.0, -60.0], 500.0, 300.0));
    let q = proposals(&objects)["DIM"].role.clone().unwrap_err();
    assert!(
        q.text
            .contains("Dimensions or the drawing's frame: choose Leave out."),
        "{}",
        q.text
    );
    let s = settings(&[
        ("CUT", Role::Cut),
        ("HOLES", Role::Cut),
        ("DIM", Role::LeaveOut),
    ]);
    assert_eq!(parts_of(&objects, &s).unwrap(), ["P H", "Q"]);
    assert!(
        understood(&objects, &s)
            .ends_with("4 outlines inside your parts are left out (layer DIM).")
    );
}

#[test]
fn an_earlier_nest_is_no_dimension() {
    let mut objects = panel("NEST_COTE GAUCHE", 0.5);
    objects[..4].iter_mut().for_each(|o| o.selected = false);
    let text = &parts_of(&objects, &guessed(&objects)).unwrap_err()[0].text;
    assert!(text.contains("(from an earlier nest)"), "{text}");
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
    fn of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}

/// What the person does who knows what is on a layer: P a plate, H a hole, F the frame, D dimensions.
fn truth(objects: &[Object], layer: &str) -> Role {
    let has = |c: char| {
        objects
            .iter()
            .any(|o| o.layer == layer && o.handle.starts_with(c))
    };
    if has('P') || has('H') {
        Role::Cut
    } else {
        Role::LeaveOut
    }
}

/// Plates closed, of lines that meet, or with gaps, their holes, a frame and dimensions on layers
/// of all names, any of them not selected. The person answers what is asked and does what the
/// refusals say. Where a hole ends up without its plate, or a plate without its holes, or either
/// of them stays behind, it is said on which layer.
#[test]
fn nothing_stays_behind_without_a_word() {
    let r = &mut Random(3);
    let (mut fine, mut told, mut stopped) = (0, 0, 0);
    for case in 0..1500 {
        let plates = r.of(&[
            "PLATE",
            "CUT",
            "0",
            "COTE GAUCHE",
            "OUTER DIMENSION",
            "Masse",
            "COTES",
        ]);
        let holes = r.of(&["HOLES", "0", "A", "KISS CUT", "COTE TROUS", "DIM"]);
        let frame = r.of(&["", "0", "FRAME", "DIM"]);
        let dims = r.of(&["", "", "DIM", "0", "A1", "COTES"]);
        let gap = [-1.0, 0.0, 0.0, 0.01, 0.2, 1.5, 7.0][r.below(7)];
        let mut objects = vec![];
        for i in 0..1 + r.below(4) {
            let [x, y] = [170.0 * (i % 2) as f64, 140.0 * (i / 2) as f64];
            if gap < 0.0 {
                objects.push(rect(&format!("P{i}_0"), plates, [x, y], 120.0, 80.0));
            } else {
                objects.extend(four(&format!("P{i}_"), plates, [x, y], 120.0, 80.0, gap));
            }
            for (k, [a, b]) in [[25.0, 25.0], [90.0, 55.0]].into_iter().enumerate() {
                match r.below(3) {
                    0 => objects.extend(four(
                        &format!("H{i}{k}_"),
                        holes,
                        [x + a - 6.0, y + b - 6.0],
                        12.0,
                        12.0,
                        0.0,
                    )),
                    1 => objects.push(rect(
                        &format!("H{i}{k}_0"),
                        holes,
                        [x + a - 6.0, y + b - 6.0],
                        12.0,
                        12.0,
                    )),
                    _ => objects.push(circle(&format!("H{i}{k}_0"), holes, [x + a, y + b], 6.0)),
                }
            }
            if !dims.is_empty() {
                let lines = [
                    ([x, y - 10.0], [x + 90.0, y - 10.0]),
                    ([x, y - 1.5], [x, y - 11.5]),
                    ([x + 90.0, y - 1.5], [x + 90.0, y - 11.5]),
                    ([x - 10.0, y], [x - 10.0, y + 55.0]),
                    ([x - 1.5, y], [x - 11.5, y]),
                    ([x - 1.5, y + 55.0], [x - 11.5, y + 55.0]),
                ];
                for (k, (a, b)) in lines.into_iter().enumerate() {
                    objects.push(line(&format!("D{i}{k}"), dims, a, b));
                }
            }
        }
        if !frame.is_empty() {
            objects.push(rect("F", frame, [-40.0, -40.0], 400.0, 320.0));
        }
        let off = r.of(&["", "", "", plates, holes, frame, dims]);
        objects
            .iter_mut()
            .filter(|o| o.layer == off)
            .for_each(|o| o.selected = false);
        if objects.iter().all(|o| !o.selected) {
            continue;
        }
        let mut s = guessed(&objects);
        let chosen: Vec<&Object> = objects.iter().filter(|o| o.selected).collect();
        for o in chosen {
            s.roles
                .entry(o.layer.clone())
                .or_insert_with(|| truth(&objects, &o.layer));
        }
        let mut answered = BTreeMap::new();
        let prepared = loop {
            match prepare(&objects, &s) {
                Ok(prepared) => break Some(prepared),
                Err(notices) => {
                    // What the text offers for what this is.
                    let offers = |layer: &&String| {
                        let role = truth(&objects, layer);
                        let name = if role == Role::Cut {
                            "Cut"
                        } else {
                            "Leave out"
                        };
                        notices[0].text.contains(&format!("set {layer} to {name}"))
                    };
                    let layers: std::collections::BTreeSet<&String> =
                        objects.iter().map(|o| &o.layer).collect();
                    let next = layers
                        .into_iter()
                        .filter(offers)
                        .find(|l| !answered.contains_key(*l));
                    let Some(layer) = next else { break None };
                    answered.insert(layer.clone(), ());
                    s.roles.insert(layer.clone(), truth(&objects, layer));
                }
            }
        };
        let Some(prepared) = prepared else {
            stopped += 1;
            continue;
        };
        // Whose objects are together in a part, by the number after the letter.
        let of = |handle: &str| handle.chars().nth(1);
        let parts: Vec<Vec<&str>> = (0..prepared.parts)
            .map(|p| prepared.members(p).collect())
            .collect();
        let is_whole = |plate: char| {
            let own = |c: char| {
                objects
                    .iter()
                    .filter(move |o| o.handle.starts_with(c) && of(&o.handle) == Some(plate))
            };
            let with = parts
                .iter()
                .find(|p| p.iter().any(|h| h.starts_with('P') && of(h) == Some(plate)));
            with.is_some_and(|p| {
                own('P')
                    .chain(own('H'))
                    .all(|o| p.contains(&o.handle.as_str()))
            })
        };
        let plates_drawn: std::collections::BTreeSet<char> = objects
            .iter()
            .filter(|o| o.handle.starts_with('P'))
            .filter_map(|o| of(&o.handle))
            .collect();
        // As a mark a hole goes along, but it isn't cut.
        let are_cut = s.roles.get(holes) == Some(&Role::Cut);
        if are_cut && plates_drawn.into_iter().all(is_whole) {
            fine += 1;
            continue;
        }
        told += 1;
        // The sheet's frame as a part has everything in it, and "1 part" says so.
        let framed = parts.iter().any(|p| p.contains(&"F"));
        let says = |layer: &str| {
            prepared
                .warnings
                .iter()
                .chain(&prepared.notes)
                .any(|n| n.text.contains(&format!("layer {layer}")))
        };
        assert!(
            framed || says(plates) || says(holes),
            "{case}: plates on {plates}, gap {gap}, holes on {holes}, frame on {frame:?}, dimensions on {dims:?}, {off:?} not selected, {:?}: {} {:?} {:?}",
            s.roles,
            prepared.understood,
            prepared.warnings,
            prepared.notes
        );
    }
    assert!(fine > 300 && told > 200, "{fine} {told} {stopped}");
}
