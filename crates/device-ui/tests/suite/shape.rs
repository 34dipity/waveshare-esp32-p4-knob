use core::f64::consts::{PI, TAU};

use device_core::input::contact::Point;
use device_ui::{
    canvas::{Ink, SIDE},
    geometry::{Angle, Length, Position, Rectangle, Sweep},
};

use crate::support::{Frame, area, assert_matches, at, every_pixel};

const SLACK: f64 = 2.0;

fn disc_distance(x: f64, y: f64, center: (f64, f64), radius: f64) -> f64 {
    (x - center.0).hypot(y - center.1) - radius
}

#[test]
fn a_length_counts_in_256ths_of_a_pixel() {
    assert_eq!(Length::px(1).units(), 256);
    assert_eq!(Length::half_px(3).units(), 384);
    assert_eq!(Length::px(-2).units(), -512);
    assert_eq!(Length::ZERO.units(), 0);
    assert!(Length::px(2) > Length::half_px(3));
}

#[test]
fn a_position_names_a_corner_or_the_middle_of_a_pixel() {
    assert_eq!(Position::CENTER, Position::px(233, 233));
    assert_eq!(Position::px(3, 5).x, Length::px(3));
    assert_eq!(Position::px(3, 5).y, Length::px(5));
    let middle = Position::middle_of(Point { x: 3, y: 5 });
    assert_eq!(
        (middle.x, middle.y),
        (Length::half_px(7), Length::half_px(11))
    );
}

#[test]
fn a_disc_fades_over_one_pixel_at_its_edge() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.disc(Position::px(200, 260), Length::half_px(101), Ink::White);
    assert_matches(&canvas, SLACK, |x, y| {
        disc_distance(x, y, (200.0, 260.0), 50.5)
    });
    assert!((area(&canvas) - PI * 50.5 * 50.5).abs() < 8.0);
}

#[test]
fn a_pixel_whose_middle_lies_on_the_edge_gets_half_the_ink() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.disc(
        Position::middle_of(Point { x: 233, y: 233 }),
        Length::px(10),
        Ink::White,
    );
    assert_eq!(at(&canvas, 233, 233), 255);
    assert_eq!(at(&canvas, 242, 233), 255);
    assert_eq!(at(&canvas, 243, 233), 128);
    assert_eq!(at(&canvas, 244, 233), 0);
    assert_eq!(at(&canvas, 233, 223), 128);
    assert_eq!(at(&canvas, 223, 233), 128);
    assert_eq!(at(&canvas, 233, 243), 128);
}

#[test]
fn a_disc_around_the_panel_center_mirrors_in_eight_ways() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.disc(Position::CENTER, Length::px(77), Ink::White);
    let last = SIDE - 1;
    for (x, y, _) in every_pixel() {
        let here = at(&canvas, x, y);
        assert_eq!(here, at(&canvas, last - x, y), "{x}, {y}");
        assert_eq!(here, at(&canvas, x, last - y), "{x}, {y}");
        assert_eq!(here, at(&canvas, y, x), "{x}, {y}");
    }
}

#[test]
fn a_disc_beyond_the_panel_paints_the_panel_alone() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.disc(Position::px(-500, 9_000), Length::px(20_000), Ink::White);
    for (x, y, inside) in every_pixel() {
        assert_eq!(at(&canvas, x, y), if inside { 255 } else { 0 }, "{x}, {y}");
    }
}

#[test]
fn a_disc_without_a_radius_paints_nothing() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.fill(Ink::White);
    let middle = Position::middle_of(Point { x: 233, y: 233 });
    canvas.disc(middle, Length::ZERO, Ink::Black);
    canvas.disc(middle, Length::px(-40), Ink::Black);
    for (x, y, inside) in every_pixel() {
        assert_eq!(at(&canvas, x, y), if inside { 255 } else { 0 }, "{x}, {y}");
    }
}

#[test]
fn black_ink_carves_a_disc_out_of_white() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.fill(Ink::White);
    canvas.disc(Position::px(233, 150), Length::px(30), Ink::Black);
    assert_matches(&canvas, SLACK, |x, y| {
        -disc_distance(x, y, (233.0, 150.0), 30.0)
    });
}

#[test]
fn a_length_stays_within_the_range_that_distances_can_square() {
    assert_eq!(Length::px(i32::MAX), Length::LIMIT);
    assert_eq!(Length::px(i32::MIN), Length::px(-16_384));
    assert_eq!(Length::half_px(i32::MAX), Length::px(16_384));
    assert_eq!(Length::LIMIT.units(), 1 << 22);
}

#[test]
fn a_ring_covers_the_band_inside_its_outer_radius() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.ring(
        Position::px(250, 210),
        Length::half_px(201),
        Length::px(12),
        Ink::White,
    );
    assert_matches(&canvas, SLACK, |x, y| {
        let from_center = (x - 250.0).hypot(y - 210.0);
        (from_center - 100.5).max(88.5 - from_center)
    });
    let band = PI * (100.5 * 100.5 - 88.5 * 88.5);
    assert!((area(&canvas) - band).abs() < 16.0);
}

#[test]
fn a_ring_as_thick_as_its_radius_is_a_disc() {
    let (mut ring, mut disc) = (Frame::new(), Frame::new());
    let (mut ring, mut disc) = (ring.canvas(), disc.canvas());
    for thickness in [40, 41, 500] {
        ring.fill(Ink::Black);
        ring.ring(
            Position::middle_of(Point { x: 100, y: 233 }),
            Length::px(40),
            Length::px(thickness),
            Ink::White,
        );
        disc.fill(Ink::Black);
        disc.disc(
            Position::middle_of(Point { x: 100, y: 233 }),
            Length::px(40),
            Ink::White,
        );
        assert!(ring.pixels()[..] == disc.pixels()[..], "{thickness}");
    }
}

#[test]
fn a_ring_without_a_radius_or_a_thickness_paints_nothing() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.ring(Position::CENTER, Length::px(90), Length::ZERO, Ink::White);
    canvas.ring(Position::CENTER, Length::px(90), Length::px(-4), Ink::White);
    canvas.ring(Position::CENTER, Length::ZERO, Length::px(4), Ink::White);
    assert_eq!(area(&canvas), 0.0);
}

fn box_distance(x: f64, y: f64, middle: (f64, f64), half: (f64, f64), corner: f64) -> f64 {
    let across = (x - middle.0).abs() - (half.0 - corner);
    let down = (y - middle.1).abs() - (half.1 - corner);
    across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - corner
}

#[test]
fn a_rounded_rectangle_fades_at_its_corners() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.rounded_rectangle(
        Rectangle {
            left: Length::half_px(241),
            top: Length::px(180),
            width: Length::px(151),
            height: Length::half_px(161),
        },
        Length::px(24),
        Ink::White,
    );
    assert_matches(&canvas, SLACK, |x, y| {
        box_distance(x, y, (196.0, 220.25), (75.5, 40.25), 24.0)
    });
    let expected = 151.0 * 80.5 - (4.0 - PI) * 24.0 * 24.0;
    assert!((area(&canvas) - expected).abs() < 8.0);
}

#[test]
fn a_rectangle_on_pixel_boundaries_has_hard_edges() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.rounded_rectangle(
        Rectangle {
            left: Length::px(150),
            top: Length::px(200),
            width: Length::px(96),
            height: Length::px(40),
        },
        Length::ZERO,
        Ink::White,
    );
    for (x, y, _) in every_pixel() {
        let inside = (150..246).contains(&x) && (200..240).contains(&y);
        assert_eq!(at(&canvas, x, y), if inside { 255 } else { 0 }, "{x}, {y}");
    }
}

#[test]
fn a_corner_larger_than_half_a_side_shrinks_to_half_the_shorter_side() {
    let (mut wide, mut exact) = (Frame::new(), Frame::new());
    let (mut wide, mut exact) = (wide.canvas(), exact.canvas());
    let rectangle = Rectangle {
        left: Length::px(120),
        top: Length::px(210),
        width: Length::px(200),
        height: Length::px(48),
    };
    wide.rounded_rectangle(rectangle, Length::px(900), Ink::White);
    exact.rounded_rectangle(rectangle, Length::px(24), Ink::White);
    assert!(wide.pixels()[..] == exact.pixels()[..]);
    assert!(area(&wide) > 9_000.0);
}

#[test]
fn a_rectangle_without_a_width_or_a_height_paints_nothing() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    for (width, height) in [(0, 40), (40, 0), (-8, 40), (40, -8)] {
        canvas.rounded_rectangle(
            Rectangle {
                left: Length::px(200),
                top: Length::px(200),
                width: Length::px(width),
                height: Length::px(height),
            },
            Length::px(4),
            Ink::White,
        );
    }
    assert_eq!(area(&canvas), 0.0);
}

fn capsule_distance(x: f64, y: f64, from: (f64, f64), to: (f64, f64), thickness: f64) -> f64 {
    let (along_x, along_y) = (to.0 - from.0, to.1 - from.1);
    let length_squared = along_x * along_x + along_y * along_y;
    let part = if length_squared == 0.0 {
        0.0
    } else {
        (((x - from.0) * along_x + (y - from.1) * along_y) / length_squared).clamp(0.0, 1.0)
    };
    (x - from.0 - along_x * part).hypot(y - from.1 - along_y * part) - thickness / 2.0
}

#[test]
fn a_capsule_wraps_a_stroke_with_round_ends() {
    for (from, to) in [
        ((120.0, 300.0), (330.0, 170.0)),
        ((330.0, 170.0), (120.0, 300.0)),
        ((233.0, 100.0), (233.0, 380.0)),
        ((90.5, 233.0), (400.5, 233.0)),
        ((200.0, 200.0), (203.0, 204.0)),
    ] {
        let mut frame = Frame::new();
        let mut canvas = frame.canvas();
        let place = |(x, y): (f64, f64)| Position {
            x: Length::half_px((x * 2.0) as i32),
            y: Length::half_px((y * 2.0) as i32),
        };
        canvas.capsule(place(from), place(to), Length::px(14), Ink::White);
        assert_matches(&canvas, SLACK, |x, y| {
            capsule_distance(x, y, from, to, 14.0)
        });
    }
}

#[test]
fn a_capsule_between_equal_ends_is_a_disc() {
    let (mut capsule, mut disc) = (Frame::new(), Frame::new());
    let (mut capsule, mut disc) = (capsule.canvas(), disc.canvas());
    let middle = Position::px(300, 144);
    capsule.capsule(middle, middle, Length::px(30), Ink::White);
    disc.disc(middle, Length::px(15), Ink::White);
    assert!(capsule.pixels()[..] == disc.pixels()[..]);
    assert!(area(&disc) > 700.0);
}

#[test]
fn a_capsule_without_a_thickness_paints_nothing() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    let from = Position::middle_of(Point { x: 100, y: 233 });
    let to = Position::middle_of(Point { x: 366, y: 233 });
    canvas.capsule(from, to, Length::ZERO, Ink::White);
    canvas.capsule(from, to, Length::px(-6), Ink::White);
    assert_eq!(area(&canvas), 0.0);
}

struct Arc {
    center: (f64, f64),
    radius: f64,
    thickness: f64,
    start: i32,
    sweep: i32,
}

impl Arc {
    fn turns(&self) -> (f64, f64) {
        let radians = |steps: u16| f64::from(steps) / f64::from(Angle::TURN) * TAU;
        (
            radians(Angle::degrees(self.start).value()),
            radians(Sweep::degrees(self.sweep).value()),
        )
    }

    fn end(&self, turn: f64) -> (f64, f64) {
        let middle = self.radius - self.thickness / 2.0;
        (
            self.center.0 + middle * turn.sin(),
            self.center.1 - middle * turn.cos(),
        )
    }

    fn distance(&self, x: f64, y: f64) -> f64 {
        let (across, down) = (x - self.center.0, y - self.center.1);
        let middle = self.radius - self.thickness / 2.0;
        let (start, sweep) = self.turns();
        let from_start = (across.atan2(-down) - start).rem_euclid(TAU);
        let away = if from_start <= sweep {
            (across.hypot(down) - middle).abs()
        } else {
            let (first, last) = (self.end(start), self.end(start + sweep));
            (x - first.0)
                .hypot(y - first.1)
                .min((x - last.0).hypot(y - last.1))
        };
        away - self.thickness / 2.0
    }

    fn paint(&self, canvas: &mut device_ui::canvas::Canvas<'_>, ink: Ink) {
        canvas.arc(
            Position {
                x: Length::half_px((self.center.0 * 2.0) as i32),
                y: Length::half_px((self.center.1 * 2.0) as i32),
            },
            Length::half_px((self.radius * 2.0) as i32),
            Length::half_px((self.thickness * 2.0) as i32),
            Angle::degrees(self.start),
            Sweep::degrees(self.sweep),
            ink,
        );
    }
}

#[test]
fn an_arc_follows_its_sweep_and_ends_in_round_caps() {
    for (start, sweep) in [
        (225, 270),
        (0, 90),
        (300, 120),
        (45, 180),
        (90, 315),
        (135, 45),
        (180, 0),
    ] {
        let arc = Arc {
            center: (233.0, 233.0),
            radius: 200.0,
            thickness: 24.0,
            start,
            sweep,
        };
        let mut frame = Frame::new();
        let mut canvas = frame.canvas();
        arc.paint(&mut canvas, Ink::White);
        assert_matches(&canvas, 3.0, |x, y| arc.distance(x, y));
        assert!(area(&canvas) > 400.0, "start {start} sweep {sweep}");
    }
}

#[test]
fn an_arc_off_the_panel_center_keeps_its_shape() {
    let arc = Arc {
        center: (180.5, 260.0),
        radius: 90.5,
        thickness: 9.0,
        start: 200,
        sweep: 250,
    };
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    canvas.fill(Ink::White);
    arc.paint(&mut canvas, Ink::Black);
    assert_matches(&canvas, 3.0, |x, y| -arc.distance(x, y));
}

#[test]
fn an_arc_of_a_whole_turn_is_a_ring() {
    let (mut arc, mut ring) = (Frame::new(), Frame::new());
    let (mut arc, mut ring) = (arc.canvas(), ring.canvas());
    for start in [0, 77, 180, 359] {
        arc.fill(Ink::Black);
        arc.arc(
            Position::CENTER,
            Length::px(150),
            Length::px(20),
            Angle::degrees(start),
            Sweep::TURN,
            Ink::White,
        );
        ring.fill(Ink::Black);
        ring.ring(
            Position::CENTER,
            Length::px(150),
            Length::px(20),
            Ink::White,
        );
        assert!(arc.pixels()[..] == ring.pixels()[..], "{start}");
    }
    assert!(area(&ring) > 17_000.0);
}

#[test]
fn an_arc_without_a_radius_or_a_thickness_paints_nothing() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    for (radius, thickness) in [(100, 0), (100, -8), (0, 12), (-50, 12)] {
        canvas.arc(
            Position::CENTER,
            Length::px(radius),
            Length::px(thickness),
            Angle::degrees(30),
            Sweep::degrees(200),
            Ink::White,
        );
    }
    assert_eq!(area(&canvas), 0.0);
}

#[test]
fn shapes_beyond_the_panel_paint_the_panel_alone() {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    let far = Length::px(i32::MAX);
    canvas.rounded_rectangle(
        Rectangle {
            left: Length::px(i32::MIN),
            top: Length::px(i32::MIN),
            width: far,
            height: far,
        },
        Length::px(40),
        Ink::White,
    );
    canvas.capsule(
        Position::px(i32::MIN, i32::MIN),
        Position::px(i32::MAX, i32::MAX),
        far,
        Ink::White,
    );
    canvas.ring(Position::px(i32::MAX, 0), far, far, Ink::White);
    for (x, y, inside) in every_pixel() {
        assert!(at(&canvas, x, y) == 0 || inside, "{x}, {y}");
    }
    assert!(area(&canvas) > 100_000.0);
}
