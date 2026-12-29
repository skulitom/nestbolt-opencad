//! What someone who waits sees.
mod common;
use common::*;
use nest::*;
use std::time::Instant;

#[test]
fn progress_comes_every_second_with_the_time_left() {
    let mut s = settings(&[("CUT", Role::Cut)]);
    (s.seconds, s.copies) = (3.0, 30);
    let objects = [
        rect("1", "CUT", [0.0, 0.0], 60.0, 40.0),
        circle("2", "CUT", [20.0, 20.0], 9.0),
        circle("3", "CUT", [99.0, 20.0], 17.0),
    ];
    let prepared = prepare(&objects, &s).unwrap();
    let started = Instant::now();
    let mut calls = vec![];
    let result = search(&prepared, &mut |left, best| {
        if let Some(layout) = best {
            read(&objects, &s, layout);
            assert_eq!(layout.copies.len(), 60);
        }
        calls.push((started.elapsed().as_secs_f64(), left, best.is_some()));
    });
    let took = started.elapsed().as_secs_f64();
    assert_eq!(result.unwrap().copies.len(), 60);
    assert!(took < 8.0, "{took} s");
    let (first, left, any) = calls[0];
    assert!(first < 0.2 && left > 2.8 && !any);
    for pair in calls.windows(2) {
        assert!(pair[1].0 - pair[0].0 < 1.6, "silent too long: {calls:?}");
        assert!(pair[1].1 <= pair[0].1 && pair[1].1 >= 0.0);
        assert!(pair[1].2 >= pair[0].2, "the layout was taken back");
    }
    assert!(calls.iter().any(|c| c.2), "no layout before the end");
}

#[test]
fn the_same_drawing_gives_the_same_parts() {
    let mut objects = vec![rect("1", "CUT", [0.0, 0.0], 60.0, 40.0)];
    for i in 0..9 {
        objects.push(circle(
            &format!("H{i}"),
            "CUT",
            [6.0 + 5.5 * f64::from(i), 9.0],
            2.0,
        ));
        objects.push(text(&format!("T{i}"), "MARK", [6.0, 15.0 + f64::from(i)]));
    }
    let s = settings(&[("CUT", Role::Cut), ("MARK", Role::Mark)]);
    let (_, first) = run(&objects, &s);
    let (_, second) = run(&objects, &s);
    assert_eq!(members(&first, 0), members(&second, 0));
    // In the order of the drawing.
    assert_eq!(members(&first, 0)[..3], ["1", "H0", "T0"]);
}

#[test]
fn work_can_be_handed_to_a_thread() {
    fn moves<T: Send + Sync + 'static>() {}
    moves::<Prepared>();
}
