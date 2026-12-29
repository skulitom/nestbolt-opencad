//! The rule for each shape, against numbers worked out by hand.
mod common;
use common::*;
use nest::*;

fn is(shape: &Geometry, turn_deg: f64, shift: P, expected: Geometry) {
    let found = transform(shape, turn_deg, shift).unwrap();
    let flat = |g: &Geometry| -> Vec<f64> {
        let json = serde_json::to_value(g).unwrap();
        let mut numbers = vec![];
        fn walk(v: &serde_json::Value, out: &mut Vec<f64>) {
            match v {
                serde_json::Value::Number(n) => out.push(n.as_f64().unwrap()),
                serde_json::Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
                serde_json::Value::Object(o) => o.values().for_each(|v| walk(v, out)),
                _ => {}
            }
        }
        walk(&json, &mut numbers);
        numbers
    };
    let (a, b) = (flat(&found), flat(&expected));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert!((x - y).abs() < 1e-9, "{found:?}\n{expected:?}");
    }
    assert_eq!(
        std::mem::discriminant(&found),
        std::mem::discriminant(&expected)
    );
}

// sin and cos of 37.5 degrees.
const S: f64 = 0.608_761_429_008_720_6;
const C: f64 = 0.793_353_340_291_235_2;

#[test]
fn a_line() {
    let line = |start, end| Geometry::Line { start, end };
    let shape = line([10.0, 0.0], [10.0, 5.0]);
    is(&shape, 90.0, [1.0, 2.0], line([1.0, 12.0], [-4.0, 12.0]));
    let end = [10.0 * C - 5.0 * S, 10.0 * S + 5.0 * C];
    is(&shape, 37.5, [0.0, 0.0], line([10.0 * C, 10.0 * S], end));
}

#[test]
fn an_arc_and_a_circle() {
    let arc = |center, start_deg, end_deg| Geometry::Arc {
        center,
        radius: 4.0,
        start_deg,
        end_deg,
    };
    let shape = arc([10.0, 0.0], 300.0, 30.0);
    is(&shape, 90.0, [1.0, 2.0], arc([1.0, 12.0], 30.0, 120.0));
    is(
        &shape,
        37.5,
        [0.0, 0.0],
        arc([10.0 * C, 10.0 * S], 337.5, 67.5),
    );
    // A whole one stays whole.
    let whole = arc([0.0, 0.0], 0.0, 360.0);
    is(&whole, 90.0, [0.0, 0.0], arc([0.0, 0.0], 90.0, 450.0));
    let circle = |center| Geometry::Circle {
        center,
        radius: 4.0,
    };
    is(&circle([10.0, 0.0]), 90.0, [1.0, 2.0], circle([1.0, 12.0]));
}

#[test]
fn an_ellipse() {
    let ellipse = |center, major| Geometry::Ellipse {
        center,
        major,
        ratio: 0.5,
        start_deg: 10.0,
        end_deg: 100.0,
    };
    let shape = ellipse([10.0, 0.0], [6.0, 0.0]);
    is(&shape, 90.0, [1.0, 2.0], ellipse([1.0, 12.0], [0.0, 6.0]));
    let expected = ellipse([10.0 * C, 10.0 * S], [6.0 * C, 6.0 * S]);
    is(&shape, 37.5, [0.0, 0.0], expected);
}

#[test]
fn a_polyline_with_a_bulge() {
    let polyline = |a: P, b: P| Geometry::Polyline {
        vertices: vec![[a[0], a[1], -0.5, 1.0, 2.0], [b[0], b[1], 0.0, 0.0, 0.0]],
        closed: true,
    };
    let shape = polyline([10.0, 0.0], [10.0, 5.0]);
    is(
        &shape,
        90.0,
        [1.0, 2.0],
        polyline([1.0, 12.0], [-4.0, 12.0]),
    );
    let end = [10.0 * C - 5.0 * S, 10.0 * S + 5.0 * C];
    is(
        &shape,
        37.5,
        [0.0, 0.0],
        polyline([10.0 * C, 10.0 * S], end),
    );
}

#[test]
fn a_spline() {
    let spline = |points: Vec<P>| Geometry::Spline {
        degree: 2,
        control_points: points,
        knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        weights: vec![1.0, 0.7, 1.0],
        closed: false,
    };
    let shape = spline(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]]);
    let expected = spline(vec![[1.0, 2.0], [1.0, 12.0], [-4.0, 12.0]]);
    is(&shape, 90.0, [1.0, 2.0], expected);
}

#[test]
fn a_text() {
    let text = |at, to, rotation_deg| Geometry::Text {
        at,
        to,
        height: 3.0,
        rotation_deg,
        value: "A 4".into(),
    };
    let shape = text([10.0, 0.0], Some([10.0, 5.0]), 330.0);
    let expected = text([1.0, 12.0], Some([-4.0, 12.0]), 60.0);
    is(&shape, 90.0, [1.0, 2.0], expected);
    let to = [10.0 * C - 5.0 * S, 10.0 * S + 5.0 * C];
    let expected = text([10.0 * C, 10.0 * S], Some(to), 7.5);
    is(&shape, 37.5, [0.0, 0.0], expected);
    is(
        &text([10.0, 0.0], None, 0.0),
        90.0,
        [0.0, 0.0],
        text([0.0, 10.0], None, 90.0),
    );
}

#[test]
fn what_cannot_be_turned() {
    assert_eq!(
        transform(&unsupported("block", None, true), 0.0, [0.0; 2]),
        None
    );
    let circle = Geometry::Circle {
        center: [0.0; 2],
        radius: 1.0,
    };
    assert_eq!(transform(&circle, f64::NAN, [0.0; 2]), None);
    assert_eq!(transform(&circle, 0.0, [f64::INFINITY, 0.0]), None);
}

#[test]
fn a_quarter_turn_is_exact() {
    let circle = |center| Geometry::Circle {
        center,
        radius: 1.0,
    };
    let turned = |deg| transform(&circle([512_345.678, 0.0]), deg, [0.0; 2]).unwrap();
    assert_eq!(turned(90.0), circle([0.0, 512_345.678]));
    assert_eq!(turned(-90.0), circle([0.0, -512_345.678]));
    assert_eq!(turned(720.0), circle([512_345.678, 0.0]));
}
