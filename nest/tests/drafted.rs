//! Drawing sheets with borders, title blocks and dimensions taken apart: there is an answer for each.
mod common;
use common::follow::*;
use common::*;
use nest::*;

fn sheet(r: &mut Random) -> Sheet {
    let (columns, rows) = (1 + r.below(4), 1 + r.below(3));
    let (wide, high, space) = (
        r.within(100.0, 300.0),
        r.within(70.0, 180.0),
        r.within(40.0, 90.0),
    );
    let (same, holes) = (r.below(2) == 0, r.of(&["CUT", "HOLES"]));
    let dims = r.of(&["", "A1", "A1", "0", "DIM"]);
    let border = r.of(&["", "closed", "closed", "lines", "meet"]);
    let extra = if border.is_empty() {
        ""
    } else {
        r.of(&[
            "", "strip", "strips", "block", "overrun", "corners", "lines",
        ])
    };
    let (border_layer, extra_layer) = (r.of(&["BORDER", "0"]), r.of(&["same", "TITLE"]));
    let extra_layer = if extra_layer == "same" {
        border_layer
    } else {
        extra_layer
    };
    let (sides, from_middle, only_parts) = (1 + r.below(4), r.below(3) > 0, r.below(3) == 0);
    let strokes = r.below(2) == 0;
    let mut objects = vec![];
    for i in 0..columns * rows {
        let [x, y] = [
            (wide + space) * (i % columns) as f64,
            (high + space) * (i / columns) as f64,
        ];
        let mut size = |all: f64| if same { all } else { all * r.within(0.6, 1.0) };
        let (w, h) = (size(wide), size(high));
        objects.push(rect(&format!("P{i}_"), "CUT", [x, y], w, h));
        let e = 0.25 * f64::min(w, h);
        let at = [[x + e, y + e], [x + w - e, y + h - e]];
        for (k, at) in at.into_iter().enumerate() {
            objects.push(circle(&format!("H{i}_{k}"), holes, at, 0.3 * e));
        }
        if dims.is_empty() {
            continue;
        }
        // Like dimensions that were taken apart: sizes outside, hole distances nearer.
        let mut n = 0;
        let mut add = |a: P, b: P| {
            objects.push(line(&format!("D{i}_{n}"), dims, a, b));
            n += 1;
        };
        let (gap, over) = (0.625, 1.25);
        for side in 0..sides {
            let mut dimension = |from: P, to: P, off: f64| {
                // Across for the sides below and above, upright for those at the left and the right.
                let axis = side % 2;
                let edge = [y - off, x - off, y + h + off, x + w + off][side];
                let place = |p: P| {
                    if axis == 0 {
                        [p[0], edge]
                    } else {
                        [edge, p[1]]
                    }
                };
                add(place(from), place(to));
                for p in [from, to] {
                    let end = place(p);
                    let along = |t: f64| if axis == 0 { [p[0], t] } else { [t, p[1]] };
                    let (a, b) = (p[1 - axis], end[1 - axis]);
                    let way = (b - a).signum();
                    add(along(a + gap * way), along(b + over * way));
                    if strokes {
                        add([end[0] - 1.5, end[1] - 1.5], [end[0] + 1.5, end[1] + 1.5]);
                    }
                }
            };
            let corner = [[x, y], [x, y], [x, y + h], [x + w, y]][side];
            if from_middle {
                dimension(corner, at[0], 8.0);
                dimension(corner, at[1], 15.0);
            }
            let other = [[x + w, y], [x, y + h], [x + w, y + h], [x + w, y + h]][side];
            dimension(corner, other, 23.0);
        }
    }
    let (w, h) = (
        (wide + space) * columns as f64,
        (high + space) * rows as f64,
    );
    let (x0, y0, x1, y1) = (-60.0, -90.0, w + 30.0, h + 60.0);
    let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    match border {
        "closed" => objects.push(rect("F", border_layer, c[0], x1 - x0, y1 - y0)),
        "lines" | "meet" => {
            // Ends that meet, or run on by a little.
            let by = if border == "meet" { 0.0 } else { 3.0 };
            let sides = [
                ([x0 - by, y0], [x1 + by, y0]),
                ([x1, y0 - by], [x1, y1 + by]),
                ([x1 + by, y1], [x0 - by, y1]),
                ([x0, y1 + by], [x0, y0 - by]),
            ];
            for (k, (a, b)) in sides.into_iter().enumerate() {
                objects.push(line(&format!("F_{k}"), border_layer, a, b));
            }
        }
        _ => {}
    }
    let mut lines: Vec<(P, P)> = vec![];
    let middle = (x0 + x1) / 2.0;
    if ["strip", "strips"].contains(&extra) {
        lines.extend([
            ([x0, y0 + 30.0], [x1, y0 + 30.0]),
            ([x0, y0 + 15.0], [x1, y0 + 15.0]),
            ([middle, y0], [middle, y0 + 30.0]),
        ]);
    }
    if extra == "strips" {
        lines.extend([
            ([x0, y1 - 12.0], [x1, y1 - 12.0]),
            ([x0, y1 - 24.0], [x1, y1 - 24.0]),
        ]);
    }
    if extra == "block" {
        // Title block, parts list at the right, filing strip at the left.
        lines.extend([
            ([middle, y0], [middle, y0 + 28.0]),
            ([middle, y0 + 28.0], [x1, y0 + 28.0]),
            ([x1 - 18.0, y0 + 28.0], [x1 - 18.0, y1]),
            ([x0 + 15.0, y0], [x0 + 15.0, y1]),
        ]);
    }
    if ["overrun", "corners", "lines"].contains(&extra) {
        let g = match extra {
            "overrun" => -4.0,
            "corners" => 12.0,
            _ => 0.0,
        };
        let (a, b, c, d) = (x0 + 10.0, y0 + 10.0, x1 - 10.0, y1 - 10.0);
        lines.extend([
            ([a + g, b], [c - g, b]),
            ([c, b + g], [c, d - g]),
            ([c - g, d], [a + g, d]),
            ([a, d - g], [a, b + g]),
        ]);
    }
    for (k, (a, b)) in lines.into_iter().enumerate() {
        objects.push(line(&format!("G_{k}"), extra_layer, a, b));
    }
    if only_parts {
        let other = objects
            .iter_mut()
            .filter(|o| !o.handle.starts_with(['P', 'H']));
        other.for_each(|o| o.selected = false);
    }
    let what = format!(
        "{columns} x {rows} plates, holes on {holes}, dimensions on {dims:?} x{sides} from the middle {from_middle} strokes {strokes}, border {border:?} on {border_layer}, {extra:?} on {extra_layer}, only the parts selected {only_parts}"
    );
    Sheet {
        objects,
        picked: (0..columns * rows).collect(),
        what,
    }
}

#[test]
fn every_sheet_has_an_answer() {
    let r = &mut Random(27);
    let mut erased = 0;
    for n in 0..300 {
        let mut sheet = sheet(r);
        // A frame of two lines looks like a plate in a frame: the text says which line to erase.
        let is_double = sheet.what.contains("\"lines\" on");
        let end = match followed(&sheet) {
            End::Stuck(why) if is_double => {
                let last = why.rsplit(" | ").next().unwrap();
                let line = if last.ends_with("erase the inner one.") {
                    'G'
                } else {
                    assert!(last.ends_with("erase the outline round it."), "{n}: {why}");
                    'F'
                };
                sheet.objects.retain(|o| !o.handle.starts_with(line));
                erased += 1;
                followed(&sheet)
            }
            end => end,
        };
        assert!(
            matches!(end, End::Right { .. }),
            "{n}: {}: {end:?}",
            sheet.what
        );
    }
    assert!(erased > 10, "{erased}");
}

/// The question about a border says how many plates lie in it. Dimensions side by side, whose ends
/// all but meet, are no outlines.
#[test]
fn a_border_goes_round_plates_and_not_round_dimensions() {
    let r = &mut Random(28);
    let mut asked = 0;
    for n in 0..1500 {
        let sheet = sheet(r);
        let objects = sheet.objects.iter();
        let has_others = |o: &Object| o.layer == "BORDER" && o.handle != "F";
        if sheet.what.contains("\"lines\" on") || objects.clone().any(has_others) {
            continue;
        }
        let found = proposals(&sheet.objects);
        if let Some(Err(question)) = found.get("BORDER").map(|p| &p.role) {
            let plates = sheet.picked.len();
            let others = if plates == 1 { "other" } else { "others" };
            let says = format!("Goes round {plates} {others}.");
            assert_eq!(question.reason, says, "{n}: {}", sheet.what);
            asked += 1;
        }
    }
    assert!(asked > 100, "{asked}");
}

/// Dimensions from the middles of two holes, left out: their lines reach into the plate, and make
/// no outline there. A real one that a line of them is tied to does.
#[test]
fn only_outlines_in_a_part_are_called_outlines() {
    let mut objects = vec![
        rect("P", "CUT", [0.0, 0.0], 200.0, 120.0),
        circle("H0", "CUT", [40.0, 30.0], 8.0),
        circle("H1", "CUT", [150.0, 90.0], 8.0),
    ];
    let mut add = |a: P, b: P| {
        let handle = format!("D{}", objects.len());
        objects.push(line(&handle, "A1", a, b));
    };
    for (to, off) in [
        ([40.0, 30.0], 10.0),
        ([150.0, 90.0], 18.0),
        ([200.0, 120.0], 26.0),
    ] {
        let [x, y]: P = to;
        add([0.0, -off], [x, -off]);
        add([0.0, -0.6], [0.0, -off - 1.2]);
        add([x, y - 0.6], [x, -off - 1.2]);
        add([-off, 0.0], [-off, y]);
        add([-0.6, 0.0], [-off - 1.2, 0.0]);
        add([x - 0.6, y], [-off - 1.2, y]);
        // The stroke at each end.
        for [u, v] in [[0.0, -off], [x, -off], [-off, 0.0], [-off, y]] {
            add([u - 1.5, v - 1.5], [u + 1.5, v + 1.5]);
        }
    }
    let s = settings(&[("CUT", Role::Cut), ("A1", Role::LeaveOut)]);
    let said = |objects: &[Object]| {
        let prepared = prepare(objects, &s).unwrap_or_else(|n| panic!("{n:?}"));
        prepared.understood
    };
    let text = said(&objects);
    assert!(
        text.contains("with 2 holes.") && !text.contains("outline"),
        "{text}"
    );
    // Arrowheads can't be read, and are none either.
    let mut arrowed = objects.clone();
    for (k, [x, y]) in [[0.0, -10.0], [40.0, -10.0], [-10.0, 0.0], [-10.0, 30.0]]
        .into_iter()
        .enumerate()
    {
        let solid = unsupported("solid", Some([x - 1.0, y - 1.0, x + 1.0, y + 1.0]), true);
        arrowed.push(object(&format!("A{k}"), "A1", solid));
    }
    let text = said(&arrowed);
    assert!(
        text.contains("with 2 holes.") && !text.contains("outline"),
        "{text}"
    );
    // An opening of four lines, one corner of it where the first extension line begins.
    let c = [[40.0, 29.4], [90.0, 29.4], [90.0, 60.0], [40.0, 60.0]];
    objects.remove(1);
    for k in 0..4 {
        objects.push(line(&format!("O{k}"), "A1", c[k], c[(k + 1) % 4]));
    }
    let text = match prepare(&objects, &s) {
        Ok(prepared) => prepared.understood,
        Err(notices) => notices[0].text.clone(),
    };
    assert!(text.contains("1 outline"), "{text}");
}

/// A border and the strips in it, all on one layer and left out: one sentence is enough.
#[test]
fn a_border_with_its_strips_is_told_once() {
    let mut objects = vec![rect("F", "BORDER", [0.0, 0.0], 574.0, 400.0)];
    for (k, y) in [20.0, 40.0, 370.0, 385.0].into_iter().enumerate() {
        objects.push(line(&format!("G{k}"), "BORDER", [0.0, y], [574.0, y]));
    }
    for i in 0..6 {
        let at = [
            90.0 + 130.0 * f64::from(i % 3),
            110.0 + 120.0 * f64::from(i / 3),
        ];
        objects.push(rect(&format!("P{i}"), "CUT", at, 100.0, 60.0));
    }
    let s = settings(&[("CUT", Role::Cut), ("BORDER", Role::LeaveOut)]);
    let text = prepare(&objects, &s)
        .unwrap_or_else(|n| panic!("{n:?}"))
        .understood;
    let says = "with 0 holes. 6 parts lie inside an outline on layer BORDER that is left out.";
    assert!(text.ends_with(says), "{text}");
}
