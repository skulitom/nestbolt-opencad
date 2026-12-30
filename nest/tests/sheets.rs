//! Sheets with dimensions as plain lines: whoever does what the texts say gets the right nest.
mod common;
use common::*;
use nest::*;
use std::collections::BTreeMap;

struct Random(u64);

impl Random {
    fn within(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        lo + (hi - lo) * ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        self.within(0.0, n as f64) as usize
    }
}

struct Sheet {
    objects: Vec<Object>,
    /// The handles of each part.
    parts: Vec<Vec<String>>,
}

/// 1 to 15 plates or bars in rows and columns, each with two holes, and beside them their sizes or
/// how far their holes are from an end, as plain lines.
fn sheet(r: &mut Random, dims: &str) -> Sheet {
    let (columns, rows) = (1 + r.below(5), 1 + r.below(3));
    let (wide, bar) = (r.within(80.0, 300.0), r.below(3) == 0);
    let high = wide
        / if bar {
            r.within(3.0, 8.0)
        } else {
            r.within(1.0, 2.5)
        };
    let space = r.within(20.0, 60.0);
    let (same, off, tick) = (r.below(2) == 0, r.within(7.0, 14.0), r.within(0.0, 3.0));
    let holes = ["CUT", "HOLES"][r.below(2)];
    let more = r.below(4) == 0;
    let (left, kinds) = (r.below(4) > 0, [r.below(4), r.below(4)]);
    let mut sheet = Sheet {
        objects: vec![],
        parts: vec![],
    };
    let mut lines = vec![];
    for i in 0..columns * rows {
        let [x, y] = [
            (wide + space) * (i % columns) as f64,
            (high + space) * (i / columns) as f64,
        ];
        let mut size = |all: f64| if same { all } else { all * r.within(0.5, 1.0) };
        let (w, h) = (size(wide), size(high));
        let e = 0.25 * f64::min(w, h);
        let mut own = vec![format!("P{i}")];
        sheet.objects.push(rect(&own[0], "CUT", [x, y], w, h));
        for (k, at) in [[x + e, y + e], [x + w - e, y + h - e]]
            .into_iter()
            .enumerate()
        {
            own.push(format!("H{i}{k}"));
            sheet.objects.push(circle(&own[k + 1], holes, at, 0.4 * e));
        }
        sheet.parts.push(own);
        // Dimensions below and to the left, and on some sheets on the other sides too, nearly a ring.
        let sides = [true, left, more && r.below(3) > 0, more && r.below(3) > 0];
        let mut ends = |n: usize, long: f64| {
            let kind = if same { kinds[n] } else { r.below(4) };
            [(0.0, long), (0.0, long - e), (e, long), (e, long - e)][kind]
        };
        for (n, _) in sides.into_iter().enumerate().filter(|(_, has)| *has) {
            let (a, b) = ends(n % 2, [w, h][n % 2]);
            let at = |t: f64, away: f64| match n {
                0 => [x + t, y - away],
                1 => [x - away, y + t],
                2 => [x + t, y + h + away],
                _ => [x + w + away, y + t],
            };
            lines.push((at(a, off), at(b, off)));
            lines.extend([a, b].map(|t| (at(t, 1.5), at(t, off + tick))));
        }
    }
    for (i, (a, b)) in lines.into_iter().enumerate() {
        sheet.objects.push(line(&format!("D{i}"), dims, a, b));
    }
    if r.below(3) > 0 {
        let (w, h) = (
            (wide + space) * columns as f64,
            (high + space) * rows as f64,
        );
        sheet
            .objects
            .push(rect("F", "FRAME", [-60.0, -60.0], w + 100.0, h + 100.0));
    }
    sheet
}

/// What a text advises for a layer, by what the person knows it to be.
fn advice(text: &str, layer: &str, dims: &str) -> Option<Role> {
    let role = |what: &str| {
        let after = &text[text.find(what)? + what.len()..];
        let way = after.split('.').next()?;
        [
            ("Leave out", Role::LeaveOut),
            ("Cut", Role::Cut),
            ("Mark", Role::Mark),
        ]
        .into_iter()
        .find(|(name, _)| {
            way.ends_with(&format!("choose {name}"))
                || way.ends_with(&format!("set {layer} to {name}"))
        })
        .map(|(_, role)| role)
    };
    match layer {
        "CUT" => role("A plate with holes:").or_else(|| role("A plate:")),
        "HOLES" => role("Holes:"),
        "FRAME" => role("he drawing's frame:").or_else(|| role("frame and title:")),
        // They are neither a plate nor a pocket.
        _ if layer == dims => role("Dimensions").or_else(|| role("frame:")),
        _ => None,
    }
}

/// The nest that comes of doing what the texts say, one answer for each layer.
fn followed(sheet: &Sheet, dims: &str) -> Result<(), String> {
    let mut s = settings(&[]);
    s.roles = guess_roles(&sheet.objects);
    let mut answers: BTreeMap<String, Role> = BTreeMap::new();
    let mut log = vec![];
    for _ in 0..6 {
        let notices = match prepare(&sheet.objects, &s) {
            Err(notices) => notices,
            Ok(prepared) => {
                let part = |p| prepared.members(p).map(str::to_owned).collect::<Vec<_>>();
                let got: Vec<Vec<String>> = (0..prepared.parts).map(part).collect();
                let plates = |p: &[String]| {
                    p.iter()
                        .filter(|h| !h.starts_with('D'))
                        .cloned()
                        .collect::<Vec<_>>()
                };
                let got: Vec<Vec<String>> = got.iter().map(|p| plates(p)).collect();
                return if got == sheet.parts {
                    Ok(())
                } else {
                    Err(format!("WRONG {got:?} after {answers:?} {log:?}"))
                };
            }
        };
        log.push(notices[0].text.clone());
        let before = answers.len();
        for layer in ["CUT", "HOLES", "FRAME", dims] {
            let about = |n: &&Notice| {
                n.text.contains(&format!("ayer {layer} "))
                    || n.text.contains(&format!("ayer {layer}."))
            };
            let said = notices
                .iter()
                .filter(about)
                .find_map(|n| advice(&n.text, layer, dims));
            if let Some(role) = said.filter(|_| !answers.contains_key(layer)) {
                answers.insert(layer.into(), role);
                s.roles.insert(layer.into(), role);
            }
        }
        if answers.len() == before {
            return Err(format!("STUCK {answers:?} {log:#?}"));
        }
    }
    Err(format!("CIRCLE {log:?}"))
}

#[test]
fn what_the_texts_say_ends_in_the_right_nest() {
    // On a layer of their own, or on the one that the frame is on.
    for (dims, frame) in [
        ("DIM", "FRAME"),
        ("A1", "FRAME"),
        ("0", "0"),
        ("DIM", "DIM"),
    ] {
        let r = &mut Random(8);
        for n in 0..200 {
            let mut sheet = sheet(r, dims);
            let frames = sheet.objects.iter_mut().filter(|o| o.layer == "FRAME");
            frames.for_each(|o| o.layer = frame.into());
            if let Err(why) = followed(&sheet, dims) {
                panic!("{dims} {n}: {why}");
            }
        }
    }
}

#[test]
fn dimensions_are_known_by_their_layers_name() {
    let r = &mut Random(8);
    let (mut asked, mut known) = (0, 0);
    for _ in 0..12 {
        let mut sheet = sheet(r, "A1");
        sheet.objects.retain(|o| o.layer != "FRAME");
        asked += usize::from(proposals(&sheet.objects)["A1"].role.is_err());
        for name in [
            "DIM",
            "A-ANNO-DIMS",
            "Dimensions 1:5",
            "dim_2",
            "BEMASSUNG",
            "Hauptbemaßung",
            "Masslinien",
            "Maße",
            "VERMASSUNG",
            "WYMIARY",
            "KOTY",
            "kóty",
            "COTES",
            "COTE",
            "Cotation",
            "COTAS",
            "ACOTADO",
            "QUOTE",
            "Quotature",
            "MAATVOERING",
            "Размеры",
        ] {
            let named = |o: &Object| Object {
                layer: if o.layer == "A1" {
                    name.into()
                } else {
                    o.layer.clone()
                },
                ..o.clone()
            };
            let objects: Vec<Object> = sheet.objects.iter().map(named).collect();
            assert_eq!(proposals(&objects)[name].role, Ok(Role::Mark), "{name}");
            // Neither as a mark, nor left out, nor not selected do they stop the nest.
            let roles = |role| settings(&[("CUT", Role::Cut), ("HOLES", Role::Cut), (name, role)]);
            for role in [Role::Mark, Role::LeaveOut] {
                assert_eq!(
                    parts_of(&objects, &roles(role)).unwrap().len(),
                    sheet.parts.len(),
                    "{name}"
                );
            }
            let mut others = objects;
            others
                .iter_mut()
                .filter(|o| o.layer == name)
                .for_each(|o| o.selected = false);
            assert_eq!(
                parts_of(&others, &roles(Role::Mark)).unwrap().len(),
                sheet.parts.len(),
                "{name}"
            );
            known += 1;
        }
    }
    assert!(asked > 2 && known > 200, "{asked} {known}");
}

/// Four sides that don't meet, on a layer whose name only sounds like dimensions.
#[test]
fn other_names_are_no_dimensions() {
    for name in [
        "DIMPLES",
        "DIMMER PLATE",
        "MASCOTA",
        "COTTER",
        "SCOTER",
        "COTTAGE",
        "MASSIV",
        "MASSIVHOLZ",
        "KOTYLEDONE",
        "QUOTED PARTS",
        "SEDIMENT",
        "PLATE",
        "RADIMIR",
    ] {
        let open = vec![
            line("L0", name, [14.0, 0.0], [186.0, 0.0]),
            line("L1", name, [200.0, 14.0], [200.0, 86.0]),
            line("L2", name, [186.0, 100.0], [14.0, 100.0]),
            line("L3", name, [0.0, 86.0], [0.0, 14.0]),
            circle("H0", "HOLES", [30.0, 30.0], 6.0),
            circle("H1", "HOLES", [170.0, 60.0], 6.0),
        ];
        assert!(proposals(&open)[name].role.is_err(), "{name}");
        let says = |role| {
            let s = settings(&[("HOLES", Role::Cut), (name, role)]);
            parts_of(&open, &s).unwrap_err()[0].text.clone()
        };
        for text in [says(Role::Cut), says(Role::Mark)] {
            assert!(
                text.contains("Dimensions or the drawing's frame: set"),
                "{text}"
            );
        }
    }
}

/// Twice the plates and twice the lines may take a little more than twice as long, not four times.
#[test]
fn many_outlines_and_many_lines_take_time_in_proportion() {
    let sheet = |n: i32| -> Vec<Object> {
        let mut objects = vec![];
        for i in 0..n * n {
            let [x, y] = [140.0 * f64::from(i % n), 140.0 * f64::from(i / n)];
            objects.push(rect(&format!("P{i}"), "CUT", [x, y], 100.0, 100.0));
            objects.push(line(
                &format!("D{i}"),
                "A1",
                [x, y - 15.0],
                [x + 90.0, y - 15.0],
            ));
        }
        objects
    };
    let time = |n: i32| {
        let objects = sheet(n);
        let run = |_| {
            let start = std::time::Instant::now();
            assert!(proposals(&objects)["A1"].role.is_err());
            start.elapsed().as_secs_f64()
        };
        (0..3).map(run).fold(f64::MAX, f64::min)
    };
    // 1,600 and 14,400 plates: 9 times as much of both, where every line with every outline is 81.
    let (few, many) = (time(40), time(120));
    assert!(many < 27.0 * few, "{few} s and {many} s");
}
