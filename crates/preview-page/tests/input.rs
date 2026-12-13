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
