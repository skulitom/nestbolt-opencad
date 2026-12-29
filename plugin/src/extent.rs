//! How far objects reach whose shape a read doesn't give: blocks, tables, texts. A read can be asked whether an
//! object meets a box, and from enough of these answers its extent follows.
use crate::read::Bounds;

/// Past every drawing.
const FAR: f64 = 1e12;

/// For each object (by its place in a list) and box, whether the object meets the box.
pub trait Ask: FnMut(&[(usize, Bounds)]) -> Result<Vec<bool>, String> {}
impl<F: FnMut(&[(usize, Bounds)]) -> Result<Vec<bool>, String>> Ask for F {}

/// The extent of each object within an area of its own, a little large; `None` where it does not reach into that.
/// Every step halves what may be missing at a side.
pub fn within(areas: &[Bounds], steps: u32, mut ask: impl Ask) -> Result<Vec<Option<Bounds>>, String> {
    let whole: Vec<_> = areas.iter().copied().enumerate().collect();
    let inside = ask(&whole)?;
    // Of each side the bracket its true place lies in; the first of the two is the outer one.
    let start = |[x0, y0, x1, y1]: Bounds| [(x0, x1), (y0, y1), (x1, x0), (y1, y0)];
    let whole = whole.into_iter().filter(|(index, _)| inside[*index]);
    let mut sides: Vec<_> = whole.map(|(index, area)| (index, start(area))).collect();
    for _ in 0..steps {
        let mut asked = Vec::with_capacity(sides.len() * 4);
        for (index, brackets) in &sides {
            for (side, (outer, inner)) in brackets.iter().enumerate() {
                let mut half = areas[*index];
                half[(side + 2) % 4] = (outer + inner) / 2.0;
                asked.push((*index, half));
            }
        }
        let met = ask(&asked)?;
        for ((_, brackets), met) in sides.iter_mut().zip(met.chunks(4)) {
            for ((outer, inner), met) in brackets.iter_mut().zip(met) {
                let middle = (*outer + *inner) / 2.0;
                *(if *met { inner } else { outer }) = middle;
            }
        }
    }
    let mut found = vec![None; areas.len()];
    for (index, brackets) in sides {
        found[index] = Some(brackets.map(|(outer, _)| outer));
    }
    Ok(found)
}

/// Whether an object is nothing but a point at the origin: the program's answer for one it knows no extent of.
pub fn only_origin(count: usize, mut ask: impl Ask) -> Result<Vec<bool>, String> {
    const NEAR: f64 = 1e-9;
    let boxes =
        [[0.0; 4], [NEAR, -FAR, FAR, FAR], [-FAR, NEAR, FAR, FAR], [-FAR, -FAR, -NEAR, FAR], [-FAR, -FAR, FAR, -NEAR]];
    let asked: Vec<_> = (0..count).flat_map(|index| boxes.map(|b| (index, b))).collect();
    Ok(ask(&asked)?.chunks(boxes.len()).map(|met| met[0] && !met[1..].contains(&true)).collect())
}

/// An x that none of the objects goes past, near the one that reaches farthest right and not below `from`.
/// Objects without an end don't count. `step` is the size of the things around.
pub fn right_end(count: usize, from: f64, step: f64, mut ask: impl Ask) -> Result<f64, String> {
    let mut past: Vec<usize> = (0..count).collect();
    let mut step = step.max(1e-3);
    let mut met = |past: &mut Vec<usize>, x: f64| {
        let asked: Vec<_> = past.iter().map(|index| (*index, [x, -FAR, FAR, FAR])).collect();
        let met = ask(&asked)?;
        if met.contains(&true) {
            let mut met = met.into_iter();
            past.retain(|_| met.next() == Some(true));
            return Ok::<_, String>(true);
        }
        Ok(false)
    };
    let endless = {
        let mut past = past.clone();
        if met(&mut past, FAR)? { past } else { Vec::new() }
    };
    past.retain(|index| !endless.contains(index));
    if past.is_empty() || !met(&mut past, from)? {
        return Ok(from);
    }
    let mut low = from;
    while met(&mut past, low + step)? {
        low += step;
        step *= 2.0;
    }
    let mut high = low + step;
    for _ in 0..10 {
        let middle = (low + high) / 2.0;
        *(if met(&mut past, middle)? { &mut low } else { &mut high }) = middle;
    }
    Ok(high)
}

/// A text by its anchor: where its letters should lie from there.
#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub at: [f64; 2],
    pub turn_deg: f64,
    pub height: f64,
    /// At least as long as the letters run.
    pub length: f64,
    /// 1 when they run on from the anchor, -1 when they end there, 0 when it is their middle.
    pub along: f64,
    /// 1 when they stand on the anchor, -1 when they hang from it, 0 when it is their middle.
    pub up: f64,
}

impl Line {
    /// A box that holds the letters, whichever way they run.
    pub fn around(&self) -> Bounds {
        let ([x, y], r) = (self.at, self.length + 4.0 * self.height);
        [x - r, y - r, x + r, y + r]
    }

    /// What the text is if its letters, drawn within `drawn`, lie on the wrong side of its anchor. One anchored in its
    /// middle can't be told; a copy of it at least covers the same place.
    pub fn turned_over(&self, [x0, y0, x1, y1]: Bounds) -> Option<&'static str> {
        /// In heights: a dash may lie below its line, and the middle of a small letter is higher than that.
        const MIDDLE: [f64; 2] = [0.05, 0.2];
        // The middle of the box is the middle of the letters, at any angle.
        let [dx, dy] = [(x0 + x1) / 2.0 - self.at[0], (y0 + y1) / 2.0 - self.at[1]];
        let (sin, cos) = self.turn_deg.to_radians().sin_cos();
        let lies = [(dx * cos + dy * sin) * self.along, (dy * cos - dx * sin) * self.up];
        let wrong = (0..2).find(|side| lies[*side] < -MIDDLE[*side] * self.height)?;
        Some(["backward text", "upside-down text"][wrong])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::overlap;

    fn asks(boxes: &[Bounds]) -> impl Ask {
        |asked: &[(usize, Bounds)]| Ok(asked.iter().map(|(index, b)| overlap(boxes[*index], *b)).collect())
    }

    #[test]
    fn extents_are_found_within_the_area_and_a_little_large() {
        let area = [0.0, 0.0, 1000.0, 500.0];
        let boxes =
            [[10.0, 20.0, 30.0, 40.0], [-50.0, 100.0, 200.0, 900.0], [2000.0, 0.0, 2100.0, 10.0], [7.0, 7.0, 7.0, 7.0]];
        let found = within(&[area; 4], 16, asks(&boxes)).unwrap();
        assert_eq!(found[2], None);
        for (index, exact) in [(0, boxes[0]), (1, [0.0, 100.0, 200.0, 500.0]), (3, boxes[3])] {
            let found = found[index].unwrap();
            for side in 0..4 {
                let out = if side < 2 { exact[side] - found[side] } else { found[side] - exact[side] };
                assert!((0.0..0.02).contains(&out), "{index} {side} {found:?}");
            }
        }
    }

    #[test]
    fn an_object_without_an_extent_is_told_from_one_that_has() {
        let boxes = [[0.0; 4], [0.0, 0.0, 5.0, 0.0], [-1.0, -1.0, 1.0, 1.0], [3.0, 3.0, 4.0, 4.0]];
        assert_eq!(only_origin(4, asks(&boxes)).unwrap(), [true, false, false, false]);
    }

    #[test]
    fn a_text_on_the_wrong_side_of_its_anchor_is_found() {
        // Letters 40 long and 7 high over a baseline through the origin, as the program would answer for them.
        let drawn = |turn_deg: f64, x: [f64; 2], y: [f64; 2]| {
            let (sin, cos) = turn_deg.to_radians().sin_cos();
            let corners = [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]];
            let corners = corners.map(|[x, y]| [x * cos - y * sin, x * sin + y * cos]);
            corners.map(|[x, y]| [x, y, x, y]).into_iter().reduce(crate::read::join).unwrap()
        };
        let line = |turn_deg, along, up| Line { at: [0.0; 2], turn_deg, height: 10.0, length: 80.0, along, up };
        let mut cases = Vec::new();
        for turn in [0.0, 90.0, 180.0, 270.0, 30.0, 135.0, 200.0, 300.5] {
            let (on, back) = ([0.4, 40.0], [-40.0, -0.4]);
            let (over, under) = ([-2.0, 7.0], [-7.0, 2.0]);
            cases.extend([
                (line(turn, 1.0, 1.0), drawn(turn, on, over), None),
                (line(turn, 1.0, 1.0), drawn(turn, back, over), Some("backward text")),
                (line(turn, 1.0, 1.0), drawn(turn, on, under), Some("upside-down text")),
                (line(turn, -1.0, -1.0), drawn(turn, back, under), None),
                (line(turn, -1.0, -1.0), drawn(turn, on, under), Some("backward text")),
                (line(turn, 0.0, 0.0), drawn(turn, [-20.0, 20.0], [-3.5, 3.5]), None),
                // A dot and a dash: on neither side.
                (line(turn, 1.0, 1.0), drawn(turn, [0.5, 1.5], [0.0, 1.0]), None),
                (line(turn, 1.0, 1.0), drawn(turn, [0.5, 6.0], [-2.0, -1.0]), None),
            ]);
        }
        let around: Vec<Bounds> = cases.iter().map(|(line, ..)| line.around()).collect();
        let boxes: Vec<Bounds> = cases.iter().map(|(_, drawn, _)| *drawn).collect();
        let found = within(&around, 12, asks(&boxes)).unwrap();
        for ((line, _, expected), found) in cases.iter().zip(found) {
            assert_eq!(line.turned_over(found.unwrap()), *expected, "{line:?}");
        }
    }

    #[test]
    fn the_right_end_is_past_everything_that_has_one() {
        let boxes = [[0.0, 0.0, 730.0, 1.0], [0.0, 0.0, 12_345.6, 1.0], [-1e300, 0.0, 1e300, 1.0]];
        let end = right_end(3, 500.0, 100.0, asks(&boxes)).unwrap();
        assert!((12_345.6..12_400.0).contains(&end), "{end}");
        assert_eq!(right_end(1, 800.0, 100.0, asks(&boxes)).unwrap(), 800.0);
        assert_eq!(right_end(0, 800.0, 100.0, asks(&[])).unwrap(), 800.0);
    }
}
