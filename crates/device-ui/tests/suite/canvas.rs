use device_core::{input::contact::Point, settings::Rotation, shift::Shift};
use device_ui::canvas::{Ink, PANEL, PIXELS, SIDE, panel_pixel, span};

use crate::support::{Frame, at, every_pixel};

const CENTER: i32 = 233;

#[test]
fn a_new_canvas_is_black() {
    let mut frame = Frame::new();
    let canvas = frame.canvas();
    assert_eq!(canvas.pixels().len(), PIXELS);
    assert!(canvas.pixels().iter().all(|pixel| *pixel == 0));
}

#[test]
fn a_pixel_outside_the_square_has_no_luminance() {
    let mut frame = Frame::new();
    let canvas = frame.canvas();
    assert_eq!(canvas.luminance(0, 0), Some(0));
    assert_eq!(canvas.luminance(SIDE - 1, SIDE - 1), Some(0));
    assert_eq!(canvas.luminance(SIDE, 0), None);
    assert_eq!(canvas.luminance(0, SIDE), None);
}

#[test]
fn the_span_of_each_row_holds_the_pixels_of_the_round_panel() {
    for (x, y, inside) in every_pixel() {
        assert_eq!(span(y).contains(&x), inside, "pixel {x}, {y}");
    }
    assert_eq!(span(0), 218..248);
    assert_eq!(span(232), 0..SIDE);
    assert_eq!(span(233), 0..SIDE);
    assert_eq!(span(SIDE - 1), 218..248);
    assert_eq!(span(SIDE), 0..0);
}

#[test]
fn filling_paints_the_round_panel_and_nothing_else() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.fill(Ink::White);
    for (x, y, inside) in every_pixel() {
        assert_eq!(at(&canvas, x, y), if inside { 255 } else { 0 }, "{x}, {y}");
    }
    canvas.fill(Ink::Black);
    assert!(canvas.pixels().iter().all(|pixel| *pixel == 0));
}

#[test]
fn full_coverage_replaces_a_pixel_and_no_coverage_keeps_it() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.blend(CENTER, CENTER, Ink::White, 0);
    assert_eq!(at(&canvas, 233, 233), 0);
    canvas.blend(CENTER, CENTER, Ink::White, 255);
    assert_eq!(at(&canvas, 233, 233), 255);
    canvas.blend(CENTER, CENTER, Ink::Black, 0);
    assert_eq!(at(&canvas, 233, 233), 255);
    canvas.blend(CENTER, CENTER, Ink::Black, 255);
    assert_eq!(at(&canvas, 233, 233), 0);
    assert_eq!(
        canvas.pixels().iter().filter(|pixel| **pixel != 0).count(),
        0
    );
}

#[test]
fn partial_coverage_mixes_the_ink_with_the_pixel() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    for (coverage, mixed) in [(1, 1), (64, 64), (128, 128), (254, 254)] {
        canvas.blend(CENTER, CENTER, Ink::Black, 255);
        canvas.blend(CENTER, CENTER, Ink::White, coverage);
        assert_eq!(at(&canvas, 233, 233), mixed, "white by {coverage}");
        canvas.blend(CENTER, CENTER, Ink::White, 255);
        canvas.blend(CENTER, CENTER, Ink::Black, coverage);
        assert_eq!(at(&canvas, 233, 233), 255 - mixed, "black by {coverage}");
    }
    canvas.blend(CENTER, CENTER, Ink::Black, 255);
    canvas.blend(CENTER, CENTER, Ink::White, 128);
    canvas.blend(CENTER, CENTER, Ink::White, 128);
    assert_eq!(at(&canvas, 233, 233), 192);
}

#[test]
fn no_blend_changes_a_pixel_off_the_round_panel() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    let side = i32::from(SIDE);
    for y in -3..side + 3 {
        for x in -3..side + 3 {
            canvas.blend(x, y, Ink::White, 255);
        }
    }
    for (x, y, inside) in every_pixel() {
        assert_eq!(at(&canvas, x, y), if inside { 255 } else { 0 }, "{x}, {y}");
    }
    for place in [i32::MIN, -1, side, i32::MAX] {
        canvas.blend(place, CENTER, Ink::Black, 255);
        canvas.blend(CENTER, place, Ink::Black, 255);
    }
    assert_eq!(
        canvas
            .pixels()
            .iter()
            .filter(|pixel| **pixel == 255)
            .count(),
        every_pixel().filter(|(_, _, inside)| *inside).count()
    );
}

#[test]
fn a_luminance_expands_to_a_panel_pixel_without_a_tint() {
    assert_eq!(panel_pixel(0), 0x0000);
    assert_eq!(panel_pixel(255), 0xFFFF);
    assert_eq!(panel_pixel(128), 0x8430);
    let mut previous = 0;
    for luminance in 0..=u8::MAX {
        let pixel = panel_pixel(luminance);
        let (red, green, blue) = (pixel >> 11, (pixel >> 5) & 0x3F, pixel & 0x1F);
        assert_eq!(red, u16::from(luminance >> 3), "{luminance}");
        assert_eq!(blue, red, "{luminance}");
        assert_eq!(green, (red << 1) | (red >> 4), "{luminance}");
        assert!(pixel >= previous, "{luminance}");
        previous = pixel;
    }
}

#[test]
fn a_quarter_turn_shows_the_content_pixel_at_300_100_at_the_panel_pixel_365_300() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.blend(300, 100, Ink::White, 255);
    let turned: Vec<u16> = canvas
        .turned_pixels(Rotation::Quarter, Shift::MIDDLE)
        .collect();
    assert_eq!(turned.len(), PIXELS);
    let lit: Vec<usize> = turned
        .iter()
        .enumerate()
        .filter(|(_, pixel)| **pixel != 0)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(lit, [300 * usize::from(SIDE) + 365]);
}

#[test]
fn each_turned_frame_shows_every_content_pixel_where_the_core_maps_it() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    for (x, y, _) in every_pixel() {
        let coverage = u8::try_from((u32::from(x) * 7 + u32::from(y) * 13) % 255 + 1).unwrap_or(1);
        canvas.blend(i32::from(x), i32::from(y), Ink::White, coverage);
    }
    for rotation in [
        Rotation::Upright,
        Rotation::Quarter,
        Rotation::Half,
        Rotation::ThreeQuarter,
    ] {
        let turned: Vec<u16> = canvas.turned_pixels(rotation, Shift::MIDDLE).collect();
        assert_eq!(turned.len(), PIXELS);
        for (x, y, _) in every_pixel() {
            let shown = rotation.to_panel(Point { x, y }, PANEL);
            let index = usize::from(shown.y) * usize::from(SIDE) + usize::from(shown.x);
            assert_eq!(
                turned[index],
                panel_pixel(at(&canvas, x, y)),
                "{rotation:?} at {x}, {y}"
            );
        }
    }
    assert!(
        canvas
            .turned_pixels(Rotation::Upright, Shift::MIDDLE)
            .eq(canvas.panel_pixels())
    );
}

#[test]
fn an_offset_moves_each_pixel_in_panel_space_after_the_turn() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.blend(300, 100, Ink::White, 255);
    let shift = Shift::PATH[4];
    assert_eq!((shift.x(), shift.y()), (2, 2));
    let lit: Vec<usize> = canvas
        .turned_pixels(Rotation::Quarter, shift)
        .enumerate()
        .filter(|(_, pixel)| *pixel != 0)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(lit, [302 * usize::from(SIDE) + 367]);
}

fn on_panel(x: i32, y: i32) -> bool {
    u16::try_from(y)
        .ok()
        .zip(u16::try_from(x).ok())
        .is_some_and(|(row, column)| span(row).contains(&column))
}

#[test]
fn an_offset_lights_no_pixel_past_the_round_edge_and_leaves_what_it_uncovers_black() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.fill(Ink::White);
    for shift in [Shift::PATH[4], Shift::PATH[12]] {
        let shifted: Vec<u16> = canvas.turned_pixels(Rotation::Upright, shift).collect();
        for (index, pixel) in shifted.iter().enumerate() {
            let side = usize::from(SIDE);
            let (x, y) = (
                i32::try_from(index % side).unwrap_or(-1),
                i32::try_from(index / side).unwrap_or(-1),
            );
            let lit =
                on_panel(x, y) && on_panel(x - i32::from(shift.x()), y - i32::from(shift.y()));
            assert_eq!(*pixel != 0, lit, "{shift:?} at {x}, {y}");
        }
    }
}

#[test]
fn a_frame_expands_pixel_by_pixel_in_row_order() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.blend(CENTER, CENTER, Ink::White, 255);
    canvas.blend(CENTER + 1, CENTER, Ink::White, 100);
    let expanded: Vec<u16> = canvas.panel_pixels().collect();
    assert_eq!(expanded.len(), PIXELS);
    let index = 233 * usize::from(SIDE) + 233;
    assert_eq!(expanded[index], 0xFFFF);
    assert_eq!(expanded[index + 1], panel_pixel(100));
    for (luminance, pixel) in canvas.pixels().iter().zip(&expanded) {
        assert_eq!(*pixel, panel_pixel(*luminance));
    }
    assert_eq!(expanded.iter().filter(|pixel| **pixel != 0).count(), 2);
}
