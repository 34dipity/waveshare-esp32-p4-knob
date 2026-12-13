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
