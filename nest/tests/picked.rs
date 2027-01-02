//! Some plates picked out of a drawing of many: what belongs to their neighbours doesn't get in the way.
mod common;
use common::follow::*;
use common::*;
use nest::*;
use std::collections::BTreeSet;

fn sheet(r: &mut Random) -> Sheet {
    let (columns, rows) = (1 + r.below(5), 1 + r.below(4));
    let (wide, high, space) = (
        r.within(80.0, 400.0),
        r.within(50.0, 200.0),
        r.within(25.0, 70.0),
    );
    let same = r.below(2) == 0;
    let holes = r.of(&["CUT", "HOLES"]);
    let bends = r.of(&["", "BEND", "BEND", "K"]);
    let dims = if bends.is_empty() {
        r.of(&["DIM", "A1", "A1", "0"])
    } else {
        r.of(&["", "", "DIM", "A1"])
    };
    let (frame, frame_layer) = (
        r.of(&["", "", "closed", "lines", "open"]),
        r.of(&["FRAME", "FRAME", "0"]),
    );
    let (own_lines, sides, count) = (r.below(2) == 0, 1 + r.below(4), r.below(4));
    let (from_middle, lines_of_plates) = (r.below(2) == 0, r.below(4) == 0);
    let mut objects = vec![];
    let total = columns * rows;
    let few = r.below(3);
    let picked: BTreeSet<usize> = match few {
        0 => [r.below(total)].into(),
        _ => (0..total).filter(|_| r.below(3) < few).collect(),
    };
    let picked = if picked.is_empty() {
        [0].into()
    } else {
        picked
    };
    for i in 0..total {
        let [x, y] = [
            (wide + space) * (i % columns) as f64,
            (high + space) * (i / columns) as f64,
        ];
        let mut size = |all: f64| if same { all } else { all * r.within(0.5, 1.0) };
        let (w, h) = (size(wide), size(high));
        let is_in = picked.contains(&i);
        let mut add = |object: Object, with: bool| {
            objects.push(Object {
                selected: is_in && with,
                ..object
            })
        };
        if lines_of_plates {
            let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
            for k in 0..4 {
                add(
                    line(&format!("P{i}_{k}"), "CUT", c[k], c[(k + 1) % 4]),
                    true,
                );
            }
        } else {
            add(rect(&format!("P{i}_"), "CUT", [x, y], w, h), true);
        }
        let e = 0.22 * f64::min(w, h);
        let at = [[x + e, y + e], [x + w - e, y + h - e], [x + w - e, y + e]];
        for (k, at) in at.into_iter().enumerate().take(count) {
            add(circle(&format!("H{i}_{k}"), holes, at, 0.3 * e), true);
        }
        if !bends.is_empty() {
            let (a, b) = (r.within(0.05, 0.4), r.within(0.05, 0.4));
            let lines = [
                ([x, y + a * h], [x + w, y + a * h]),
                ([x, y + (1.0 - a) * h], [x + w, y + (1.0 - a) * h]),
                ([x + b * w, y], [x + b * w, y + h]),
                ([x + (1.0 - b) * w, y], [x + (1.0 - b) * w, y + h]),
            ];
            for (k, (a, b)) in lines.into_iter().enumerate().take(sides) {
                add(line(&format!("B{i}_{k}"), bends, a, b), own_lines);
            }
        }
        if !dims.is_empty() {
            let (ex, ey) = if from_middle && count > 0 {
                (e, e)
            } else {
                (0.0, 0.0)
            };
            let (off, over) = (r.within(8.0, 14.0), r.within(0.0, 2.0));
            // The extension lines begin at the corner, or at a hole's middle.
            let (near_x, near_y) = if ex > 0.0 { (x + ex, y + ey) } else { (x, y) };
            let gap = if ex > 0.0 { 0.625 } else { 1.5 };
            let lines = [
                ([near_x, y - off], [x + w, y - off]),
                ([near_x, near_y - gap], [near_x, y - off - over]),
                ([x + w, y - gap], [x + w, y - off - over]),
                ([x - off, near_y], [x - off, y + h]),
                ([near_x - gap, near_y], [x - off - over, near_y]),
                ([x - gap, y + h], [x - off - over, y + h]),
                ([x, y + h + off], [x + w, y + h + off]),
                ([x, y + h + gap], [x, y + h + off + over]),
                ([x + w, y + h + gap], [x + w, y + h + off + over]),
                ([x + w + off, y], [x + w + off, y + h]),
                ([x + w + gap, y], [x + w + off + over, y]),
                ([x + w + gap, y + h], [x + w + off + over, y + h]),
            ];
            for (k, (a, b)) in lines.into_iter().enumerate().take(3 * sides) {
                add(line(&format!("D{i}_{k}"), dims, a, b), own_lines);
            }
        }
    }
    if !frame.is_empty() {
        let (w, h) = (
            (wide + space) * columns as f64,
            (high + space) * rows as f64,
        );
        let (x0, y0, x1, y1) = (-60.0, -60.0, w + 20.0, h + 20.0);
        let g = if frame == "open" {
            r.within(5.0, 30.0)
        } else {
            0.0
        };
        if frame == "closed" {
            objects.push(unselected(rect(
                "F",
                frame_layer,
                [x0, y0],
                x1 - x0,
                y1 - y0,
            )));
        } else {
            let sides = [
                ([x0 + g, y0], [x1 - g, y0]),
                ([x1, y0 + g], [x1, y1 - g]),
                ([x1 - g, y1], [x0 + g, y1]),
                ([x0, y1 - g], [x0, y0 + g]),
            ];
            for (k, (a, b)) in sides.into_iter().enumerate() {
                objects.push(unselected(line(&format!("F_{k}"), frame_layer, a, b)));
            }
        }
    }
    let what = format!(
        "{total} plates, {} picked, {count} holes on {holes}, bends on {bends:?} x{sides}, dimensions on {dims:?} x{sides} from the middle {from_middle}, own lines {own_lines}, frame {frame:?} on {frame_layer}, plates of lines {lines_of_plates}",
        picked.len()
    );
    Sheet {
        objects,
        picked,
        what,
    }
}

#[test]
fn what_is_picked_is_nested() {
    let r = &mut Random(27);
    let mut at_once = 0;
    for n in 0..300 {
        let sheet = sheet(r);
        match followed(&sheet) {
            End::Right {
                answers,
                marks: true,
                told,
            } => {
                // Every hole is on a layer that is cut, so none is left out.
                let text = told.unwrap_or_default();
                assert!(
                    !text.contains("inside your parts"),
                    "{n}: {}: {text}",
                    sheet.what
                );
                at_once += usize::from(answers == 0);
            }
            end => panic!("{n}: {}: {end:?}", sheet.what),
        }
    }
    assert!(at_once > 50, "{at_once}");
}

fn of(objects: &[Object], roles: &[(&str, Role)]) -> Result<Prepared, Vec<Notice>> {
    let mut s = settings(roles);
    s.sheet = [3000.0, 2000.0];
    prepare(objects, &s)
}

/// Two long channels with bend lines, and small plates between them. Only those are selected.
fn channels(plates: usize, bends: bool) -> Vec<Object> {
    let mut objects = vec![];
    for (n, y) in [0.0, 400.0].into_iter().enumerate() {
        objects.push(rect(&format!("C{n}"), "CUT", [0.0, y], 2000.0, 160.0));
        for (k, up) in [40.0, 120.0].into_iter().enumerate() {
            objects.push(line(
                &format!("B{n}{k}"),
                "BEND",
                [0.0, y + up],
                [2000.0, y + up],
            ));
        }
    }
    objects.iter_mut().for_each(|o| o.selected = false);
    for i in 0..plates {
        let x = 700.0 + 130.0 * i as f64;
        objects.push(rect(&format!("P{i}"), "CUT", [x, 230.0], 100.0, 100.0));
        if bends {
            objects.push(line(
                &format!("E{i}"),
                "BEND",
                [x, 250.0],
                [x + 100.0, 250.0],
            ));
        }
    }
    objects
}

#[test]
fn the_bend_lines_of_others_stop_nothing() {
    let roles = [("CUT", Role::Cut), ("BEND", Role::Mark)];
    let says = |n: usize, marks: usize, then: &str| {
        format!("{n} parts, 0 holes, {marks} marks. Largest part 100 x 100 mm with 0 holes.{then}")
    };
    for bends in [false, true] {
        let objects = channels(5, bends);
        let prepared =
            of(&objects, &roles[..1 + usize::from(bends)]).unwrap_or_else(|n| panic!("{n:?}"));
        // They lie in other outlines, and so may the sides of a plate: that is worth a word.
        let then = " 5 parts lie inside lines on layer BEND that are not selected. If they are holes, select those lines too.";
        assert_eq!(
            prepared.understood,
            says(5, if bends { 5 } else { 0 }, then)
        );
    }
    // All the bend lines caught, and only some of the plates: no question either.
    let mut objects = channels(5, true);
    objects
        .iter_mut()
        .filter(|o| o.layer == "BEND")
        .for_each(|o| o.selected = true);
    assert_eq!(proposals(&objects)["BEND"].role, Ok(Role::Mark));
    let prepared = of(&objects, &roles).unwrap_or_else(|n| panic!("{n:?}"));
    let then = " 5 parts lie inside lines on layer BEND that run through other outlines. If they are holes, close the corners of their plate.";
    assert_eq!(prepared.understood, says(5, 5, then));
}

/// Centre lines through a whole drawing go round none of the plates between them.
#[test]
fn centre_lines_through_rows_of_plates_go_round_nothing() {
    let mut objects = vec![];
    for i in 0..9 {
        let at = [320.0 * f64::from(i % 3), 220.0 * f64::from(i / 3)];
        objects.push(rect(&format!("P{i}"), "CUT", at, 200.0, 100.0));
    }
    for k in 0..3 {
        let (x, y) = (320.0 * f64::from(k), 220.0 * f64::from(k) + 50.0);
        objects.push(line(&format!("B{k}"), "CENTER", [-10.0, y], [850.0, y]));
        for x in [x + 30.0, x + 170.0] {
            objects.push(line(&format!("B{x}"), "CENTER", [x, -10.0], [x, 550.0]));
        }
    }
    assert_eq!(proposals(&objects)["CENTER"].role, Ok(Role::Mark));
    let left = of(&objects, &[("CUT", Role::Cut), ("CENTER", Role::LeaveOut)]);
    let left = left.unwrap_or_else(|n| panic!("{n:?}"));
    assert!(
        left.understood.ends_with("with 0 holes."),
        "{}",
        left.understood
    );
}

/// One line may run through thousands of outlines. The program gives up on the plugin after 30 s;
/// this takes a small part of a second.
#[test]
fn lines_through_thousands_of_outlines_are_quick() {
    let row = |y: f64, size: f64, lines: usize| {
        let (step, n) = (1.4 * size, lines as f64);
        let outline = move |i: u32| {
            let at = [step * f64::from(i), y];
            rect(&format!("P{y}_{i}"), "CUT", at, size, size)
        };
        let line = move |k: usize| {
            let y = y + size * (k as f64 + 0.5) / n;
            line(&format!("B{y}"), "SCORE", [-step, y], [4000.0 * step, y])
        };
        (0..4000)
            .map(outline)
            .chain((0..lines).map(line))
            .collect::<Vec<_>>()
    };
    // Through what is selected, and round it through two rows of holes that are not.
    let through = row(0.0, 100.0, 6);
    let mut round = [row(0.0, 3.0, 3), row(5000.0, 3.0, 3)].concat();
    round
        .iter_mut()
        .for_each(|o| o.selected = o.layer == "SCORE");
    round.extend((0..5).map(|i| {
        let at = [8000.0 + 140.0 * f64::from(i), 2450.0];
        rect(&format!("Q{i}"), "CUT", at, 100.0, 100.0)
    }));
    let started = std::time::Instant::now();
    let roles = [proposals(&through), proposals(&round)].map(|p| p["SCORE"].role.clone());
    let told = of(&round, &[("CUT", Role::Cut), ("SCORE", Role::Mark)]);
    let took = started.elapsed().as_secs_f64();
    assert!(took < 8.0, "{took} s");
    assert_eq!(roles, [Ok(Role::Mark), Ok(Role::Mark)]);
    let told = told.unwrap_or_else(|n| panic!("{n:?}")).understood;
    assert!(
        told.contains("5 parts lie inside lines on layer SCORE"),
        "{told}"
    );
}

/// Four lines that don't meet, round what is selected, and not selected themselves.
#[test]
fn lines_that_are_not_selected_are_told_where_there_may_be_holes() {
    let round = |inner: Vec<Object>| {
        let sides = [
            ([14.0, 0.0], [286.0, 0.0]),
            ([300.0, 14.0], [300.0, 186.0]),
            ([286.0, 200.0], [14.0, 200.0]),
            ([0.0, 186.0], [0.0, 14.0]),
        ];
        let side = |(n, (a, b)): (usize, (P, P))| unselected(line(&format!("L{n}"), "X", a, b));
        let objects: Vec<Object> = sides
            .into_iter()
            .enumerate()
            .map(side)
            .chain(inner)
            .collect();
        of(&objects, &[("CUT", Role::Cut)])
            .unwrap_or_else(|n| panic!("{n:?}"))
            .understood
    };
    let hole =
        |n: usize, r: f64| circle(&format!("H{n}"), "CUT", [60.0 + 90.0 * n as f64, 90.0], r);
    let says = |parts: &str, holes: &str| {
        format!(
            "{parts} inside lines on layer X that are not selected. If {holes}, select those lines too."
        )
    };
    let ends = |said: String, with: &str| assert!(said.ends_with(with), "{said}");
    ends(
        round(vec![hole(0, 20.0)]),
        &says("1 part lies", "it is a hole"),
    );
    ends(
        round(vec![hole(0, 20.0), hole(1, 15.0)]),
        &says("2 parts lie", "they are holes"),
    );
    // A countersunk hole, and an opening with a piece drawn in it, have a hole themselves.
    ends(
        round(vec![hole(0, 20.0), circle("I", "CUT", [60.0, 90.0], 9.0)]),
        &says("1 part lies", "it is a hole"),
    );
    let opening = vec![
        rect("O", "CUT", [20.0, 20.0], 200.0, 150.0),
        rect("I", "CUT", [40.0, 40.0], 90.0, 60.0),
    ];
    ends(round(opening), &says("1 part lies", "it is a hole"));
    // Nobody can tell a plate with small holes from an opening with small pieces drawn in it.
    let plate = vec![
        rect("O", "CUT", [20.0, 20.0], 200.0, 150.0),
        circle("I", "CUT", [60.0, 60.0], 8.0),
    ];
    ends(round(plate), &says("1 part lies", "it is a hole"));
}

/// Four lines round two holes whose ends all but meet, with a third line at each corner: that may
/// be anything as long as nobody has selected it. Selected, or in an earlier layout, it stops.
#[test]
fn a_tangle_of_lines_is_told_only_where_it_is_not_selected() {
    let drawn = |layer: &str, selected: bool| {
        let lines = [
            ([2.0, 0.0], [298.0, 0.0]),
            ([300.0, 2.0], [300.0, 198.0]),
            ([298.0, 200.0], [2.0, 200.0]),
            ([0.0, 198.0], [0.0, 2.0]),
            ([0.0, 0.0], [-30.0, -20.0]),
            ([300.0, 0.0], [330.0, -20.0]),
            ([300.0, 200.0], [330.0, 220.0]),
            ([0.0, 200.0], [-30.0, 220.0]),
        ];
        let mut objects = vec![
            circle("H0", "CUT", [60.0, 90.0], 20.0),
            circle("H1", "CUT", [200.0, 90.0], 15.0),
        ];
        for (k, (a, b)) in lines.into_iter().enumerate() {
            objects.push(line(&format!("S{k}"), layer, a, b));
        }
        objects[2..].iter_mut().for_each(|o| o.selected = selected);
        objects
    };
    let cut = [("CUT", Role::Cut), ("X", Role::Mark)];
    let told = of(&drawn("X", false), &cut).unwrap_or_else(|n| panic!("{n:?}"));
    assert!(told.understood.ends_with("2 parts lie inside lines on layer X that are not selected. If they are holes, select those lines too."), "{}", told.understood);
    for (layer, selected) in [("X", true), ("NEST_X", false)] {
        let Err(notices) = of(&drawn(layer, selected), &cut) else {
            panic!("{layer} went by")
        };
        assert!(
            notices[0].text.starts_with("2 parts lie inside"),
            "{}",
            notices[0].text
        );
    }
}

/// Two plates without their bend lines: what goes along is not on that layer, so it may be left out.
#[test]
fn bend_lines_that_were_forgotten_may_be_selected_or_left_out() {
    let mut objects = vec![];
    for i in 0..2 {
        let x = 300.0 * f64::from(i);
        objects.push(rect(&format!("P{i}"), "CUT", [x, 0.0], 200.0, 100.0));
        objects.push(unselected(line(
            &format!("B{i}"),
            "BEND",
            [x + 50.0, 0.0],
            [x + 50.0, 100.0],
        )));
    }
    let Err(notices) = of(&objects, &[("CUT", Role::Cut)]) else {
        panic!("nobody was told")
    };
    assert_eq!(
        notices[0].text,
        "Part 1 has something inside that is not selected: line B0 on layer BEND. Select it too, or set BEND to Leave out."
    );
    let left = of(&objects, &[("CUT", Role::Cut), ("BEND", Role::LeaveOut)]).unwrap();
    assert_eq!(left.parts, 2);
    objects.iter_mut().for_each(|o| o.selected = true);
    let whole = of(&objects, &[("CUT", Role::Cut), ("BEND", Role::Mark)]).unwrap();
    assert!(whole.understood.starts_with("2 parts, 0 holes, 2 marks."));
    // A hole that was forgotten is another matter: left out, it would be missing.
    let holes =
        [0.0, 300.0].map(|x| unselected(circle(&format!("H{x}"), "BEND", [x + 100.0, 50.0], 8.0)));
    let plates = objects
        .into_iter()
        .filter(|o| o.layer == "CUT")
        .chain(holes)
        .collect::<Vec<_>>();
    let Err(notices) = of(&plates, &[("CUT", Role::Cut)]) else {
        panic!("nobody was told")
    };
    assert!(
        notices[0]
            .text
            .ends_with("Select it too, or move it to a layer of its own and leave that out."),
        "{}",
        notices[0].text
    );
}
