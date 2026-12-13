use preview_page::{Hit, Position, hit};

#[test]
fn screen_coordinates_follow_the_display_scale_and_reject_the_corners() {
    for scale in [0.5, 1.0, 1.5, 2.0] {
        let at = |x: f64, y: f64| {
            hit(
                100.0 + x * scale,
                50.0 + y * scale,
                100.0,
                50.0,
                560.0 * scale,
            )
        };
        assert_eq!(
            at(280.0, 280.0),
            Some(Hit::Screen(Position { x: 233, y: 233 }))
        );
        assert_eq!(
            at(47.0, 280.0),
            Some(Hit::Screen(Position { x: 0, y: 233 }))
        );
        assert_eq!(
            at(512.9, 280.0),
            Some(Hit::Screen(Position { x: 465, y: 233 }))
        );
        assert!(matches!(at(513.0, 280.0), Some(Hit::Ring(_))));
        assert!(matches!(at(280.0, 0.0), Some(Hit::Ring(_))));
        assert_eq!(at(0.0, 0.0), None);
        assert_eq!(at(561.0, 280.0), None);
    }
    for width in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(hit(280.0, 280.0, 0.0, 0.0, width), None);
    }
}

use preview_page::{Drag, Gesture};

#[test]
fn a_drag_keeps_its_owner_until_release_or_cancellation() {
    let mut drag = Drag::default();
    let here = Position { x: 0, y: 12 };
    let there = Position { x: 450, y: 50 };
    assert_eq!(
        drag.start(1, Hit::Screen(here)),
        Some(Gesture::Contact(here))
    );
    assert_eq!(drag.start(2, Hit::Ring(90.0)), None);
    assert_eq!(drag.update(2, Some(there), 0.0), None);
    assert_eq!(drag.release(2), None);
    assert_eq!(drag.update(1, None, 0.0), None);
    assert_eq!(drag.update(1, Some(there), 0.0), Some(Gesture::Move(there)));
    assert_eq!(drag.release(1), Some(Gesture::Lift));
    assert_eq!(drag.release(1), None);
    assert_eq!(drag.update(1, Some(there), 0.0), None);
}

#[test]
fn the_ring_accumulates_partial_turns_across_the_angle_seam() {
    let mut drag = Drag::default();
    assert_eq!(drag.start(3, Hit::Ring(170.0)), Some(Gesture::Capture));
    assert_eq!(drag.update(3, None, 179.0), None);
    assert_eq!(drag.update(3, None, -172.0), Some(Gesture::Turn(1)));
    assert_eq!(drag.update(3, None, -131.0), Some(Gesture::Turn(2)));
    assert_eq!(drag.update(3, None, -136.0), None);
    assert_eq!(drag.update(3, None, 170.0), Some(Gesture::Turn(-3)));
    assert_eq!(drag.release(3), None);
    assert_eq!(drag.update(3, None, 129.0), None);
    assert_eq!(drag.start(4, Hit::Ring(0.0)), Some(Gesture::Capture));
    assert_eq!(drag.update(4, None, 17.9999), Some(Gesture::Turn(1)));
}

#[test]
fn keys_wheel_and_buttons_drive_the_same_dial_and_link() {
    use preview_page::{Controls, shortcut};
    let mut controls = Controls::default();
    for (key, line) in [
        ("ArrowRight", "turn cw"),
        ("ArrowUp", "turn cw"),
        ("ArrowLeft", "turn ccw"),
        ("ArrowDown", "turn ccw"),
        ("b", "press boot"),
        ("p", "press power"),
        ("t", "tilt"),
        ("l", "link"),
    ] {
        assert_eq!(shortcut(key, false), Some(line));
        assert_eq!(shortcut(key, true), None);
    }
    assert_eq!(shortcut("Escape", false), None);
    assert_eq!(controls.press("turn cw"), "turn cw");
    assert_eq!(controls.degrees(), 18.0);
    assert_eq!(controls.press("turn ccw"), "turn ccw");
    assert_eq!(controls.wheel(50.0, 0).as_deref(), Some("wheel -0.500"));
    assert_eq!(controls.degrees(), -9.0);
    assert_eq!(controls.wheel(-1.0, 1).as_deref(), Some("wheel 3.000"));
    assert_eq!(controls.degrees(), 45.0);
    assert_eq!(controls.wheel(f64::NAN, 0), None);
    assert_eq!(controls.press("link"), "link down");
    assert_eq!(controls.press("link"), "link up");
    assert_eq!(controls.press("tap 9 11"), "tap 9 11");
    for _ in 0..20 {
        controls.press("turn cw");
    }
    assert_eq!(controls.degrees(), 45.0);
}

#[test]
fn a_release_cancels_the_delayed_move_and_preserves_the_contact_order() {
    use preview_page::Moves;
    let mut moves = Moves::default();
    let start = Position { x: 1, y: 5 };
    let end = Position { x: 4, y: 6 };
    assert!(moves.hold(start));
    assert!(!moves.hold(end));
    assert_eq!(moves.flush(), Some("touch 4 6".into()));
    assert_eq!(moves.flush(), None);
    assert!(moves.hold(start));
    assert_eq!(moves.lift(), "lift");
    assert_eq!(moves.flush(), None);
    assert!(moves.hold(end));
    assert_eq!(moves.flush(), Some("touch 4 6".into()));
}

#[test]
fn a_captured_pointer_can_cross_the_square_corners_and_leave_the_ring() {
    use preview_page::project;
    let at = |x: f64, y: f64| project(x * 1.5 + 10.0, y * 1.5, 10.0, 0.0, 840.0);
    assert_eq!(
        at(47.0, 47.0).and_then(|p| p.point()),
        Some(Position { x: 0, y: 0 })
    );
    assert_eq!(at(46.9, 47.0).and_then(|p| p.point()), None);
    assert_eq!(at(513.0, 511.0).and_then(|p| p.point()), None);
    assert_eq!(at(511.0, 513.0).and_then(|p| p.point()), None);
    assert_eq!(at(280.0, -20.0).map(|p| p.angle()), Some(-90.0));
    assert!(at(f64::NAN, 0.0).is_none());
}

#[test]
fn a_lift_and_a_second_contact_wait_for_the_first_reply() {
    use preview_page::Outbox;
    let mut lines = Outbox::default();
    assert_eq!(
        lines.submit("touch 2 5".into()).as_deref(),
        Some("touch 2 5")
    );
    assert_eq!(lines.submit("lift".into()), None);
    assert_eq!(lines.submit("touch 3 5".into()), None);
    assert_eq!(lines.finish().as_deref(), Some("lift"));
    assert_eq!(lines.submit("turn cw".into()), None);
    assert_eq!(lines.finish().as_deref(), Some("touch 3 5"));
    assert_eq!(lines.finish().as_deref(), Some("turn cw"));
    assert_eq!(lines.finish(), None);
    assert_eq!(lines.submit("lift".into()).as_deref(), Some("lift"));
}

#[test]
fn a_page_reads_the_latest_lines_and_refreshes_only_a_changed_frame() -> Result<(), &'static str> {
    use preview_page::Feed;
    let mut feed = Feed::default();
    assert_eq!(feed.address(), "/state?from=0");
    assert!(feed.read("{}").is_none());
    let update = feed
        .read(r#"{"next":9,"frame":8,"lines":["<span>","two\nlines"]}"#)
        .ok_or("expected a state")?;
    assert_eq!(update.lines, ["<span>", "two\nlines"]);
    assert_eq!(update.frame.as_deref(), Some("/frame.png?frame=8"));
    assert_eq!(feed.address(), "/state?from=9");
    assert!(feed.read(r#"{"next":10,"lines":[]}"#).is_none());
    assert_eq!(feed.address(), "/state?from=9");
    assert!(
        feed.read(r#"{"next":11,"frame":8,"lines":["a","b"]}"#)
            .is_some_and(|u| u.frame.is_none())
    );
    let history = (0..400)
        .map(|n| format!("\"{n}\""))
        .collect::<Vec<_>>()
        .join(",");
    let state = format!(r#"{{"next":411,"frame":9,"lines":[{history}]}}"#);
    let lines = feed.read(&state).map(|u| u.lines).unwrap_or_default();
    assert_eq!(lines.len(), 300);
    assert_eq!(lines[0], "100");
    assert_eq!(lines[299], "399");
    assert_eq!(feed.address(), "/state?from=411");
    Ok(())
}
