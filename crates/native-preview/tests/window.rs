use device_core::input::contact::Point;
use device_preview::image::SIDE;
use native_preview::Viewport;

#[test]
fn one_touch_selects_the_pixel_under_the_cursor_at_any_scale() {
    let side = u32::from(SIDE);
    let panel: Vec<_> = (0..side * side).map(|n| n + 1).collect();
    for (width, height) in [(side, side), (side * 2, side * 2), (301, 557), (927, 465)] {
        let viewport = Viewport { width, height };
        let mut pixels = vec![0xabcdef; (width * height) as usize];
        assert!(viewport.draw(&panel, &mut pixels));
        for (i, pixel) in pixels.iter().enumerate() {
            let x = i as u32 % width;
            let y = i as u32 / width;
            let point = viewport.touch(f64::from(x) + 0.5, f64::from(y) + 0.5);
            assert_eq!(
                *pixel,
                point.map_or(0, |p| u32::from(p.y) * side + u32::from(p.x) + 1)
            );
        }
        let start = (
            (width - width.min(height)) / 2,
            (height - width.min(height)) / 2,
        );
        assert_eq!(
            viewport.touch(f64::from(start.0), f64::from(start.1)),
            Some(Point { x: 0, y: 0 })
        );
        assert_eq!(viewport.touch(f64::from(width), 0.0), None);
        assert_eq!(viewport.touch(f64::NAN, 1.0), None);
        assert_eq!(viewport.touch(-0.1, 1.0), None);
    }
}

#[test]
fn an_empty_or_incomplete_surface_takes_no_pixels_or_contact() {
    let view = Viewport {
        width: 0,
        height: 100,
    };
    assert!(view.touch(0.0, 0.0).is_none());
    assert!(!view.draw(&[], &mut []));
    let view = Viewport {
        width: 1,
        height: 1,
    };
    assert!(!view.draw(&[], &mut [0]));
    assert!(!view.draw(&[0; 1], &mut []));
}
