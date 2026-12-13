use device_core::{
    angle::Angle,
    binding::Page,
    input::{contact::Point, target::Target},
    layout::{
        GRID_CELLS, LIST, LIST_ROWS, PANEL, RING_CENTER, RING_SLOTS, grid, hit, list, page,
        pixel_at, ring,
    },
};

const SIDE: u16 = 466;
const MIDDLE: f64 = 233.0;

#[test]
fn a_place_on_a_pixel_edge_takes_the_pixel_nearer_the_middle() {
    let unit = Angle::UNIT;
    assert_eq!(
        pixel_at(0),
        233,
        "the middle lies on the edge before pixel 233"
    );
    assert_eq!(pixel_at(unit / 2), 233, "the middle of pixel 233");
    assert_eq!(pixel_at(-unit / 2), 232, "the middle of pixel 232");
    assert_eq!(
        pixel_at(unit),
        233,
        "an edge right of the middle takes the pixel before it"
    );
    assert_eq!(
        pixel_at(-unit),
        232,
        "an edge left of the middle takes the pixel after it"
    );
    assert_eq!(pixel_at(3 * unit), 235);
    assert_eq!(pixel_at(-3 * unit), 230);
}

fn every_pixel() -> impl Iterator<Item = Point> {
    (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| Point { x, y }))
}

fn middle(target: Target) -> (f64, f64) {
    match target {
        Target::Disc { center, .. } => (f64::from(center.x) + 0.5, f64::from(center.y) + 0.5),
        Target::Box {
            left,
            top,
            width,
            height,
        } => (
            f64::from(left) + f64::from(width) / 2.0,
            f64::from(top) + f64::from(height) / 2.0,
        ),
    }
}

fn outside(target: Target, x: f64, y: f64) -> f64 {
    let (middle_x, middle_y) = middle(target);
    match target {
        Target::Disc { radius, .. } => (x - middle_x).hypot(y - middle_y) - f64::from(radius),
        Target::Box { width, height, .. } => {
            let across = (x - middle_x).abs() - f64::from(width) / 2.0;
            let down = (y - middle_y).abs() - f64::from(height) / 2.0;
            across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0)
        }
    }
}

fn space(first: Target, second: Target) -> f64 {
    let (middle_x, middle_y) = middle(first);
    let reach = f64::from(first.shortest_side()) * 2.0;
    let mut nearest = f64::INFINITY;
    for step in 0..2_000 {
        let turn = f64::from(step) / 2_000.0 * core::f64::consts::TAU;
        let (across, down) = (turn.sin(), turn.cos());
        let (mut near, mut far) = (0.0, reach);
        for _ in 0..40 {
            let half = (near + far) / 2.0;
            if outside(first, middle_x + across * half, middle_y + down * half) < 0.0 {
                near = half;
            } else {
                far = half;
            }
        }
        nearest = nearest.min(outside(
            second,
            middle_x + across * near,
            middle_y + down * near,
        ));
    }
    nearest
}

fn assert_usable(targets: &[Target], context: &str) {
    for (index, target) in targets.iter().enumerate() {
        assert!(
            target.shortest_side() >= Target::SHORTEST_SIDE,
            "{context}: target {index} is {} pixels short",
            target.shortest_side()
        );
        assert!(
            target.lies_on(PANEL),
            "{context}: target {index} leaves the panel"
        );
        for (other_index, other) in targets.iter().enumerate().skip(index + 1) {
            let space = space(*target, *other);
            assert!(
                space >= f64::from(Target::GAP) - 0.5,
                "{context}: targets {index} and {other_index} are {space:.1} pixels apart"
            );
        }
    }
}

fn filled<const N: usize>(slots: [Option<Target>; N]) -> Vec<Target> {
    let targets: Vec<Target> = slots.iter().flatten().copied().collect();
    assert!(
        slots.iter().take(targets.len()).all(Option::is_some),
        "the targets fill their slots from the front"
    );
    targets
}

#[test]
fn a_target_measures_at_least_nine_millimeters() {
    let pixels_per_millimeter = f64::from(SIDE) / (1.75 * 25.4);
    assert!(f64::from(Target::SHORTEST_SIDE) / pixels_per_millimeter >= 9.0);
    assert!(f64::from(Target::SHORTEST_SIDE - 2) / pixels_per_millimeter < 9.0);
    let gap_millimeters = 8.0 / 160.0 * 25.4;
    assert!(f64::from(Target::GAP) / pixels_per_millimeter >= gap_millimeters);
    assert!(f64::from(Target::GAP - 1) / pixels_per_millimeter < gap_millimeters);
    assert_eq!(PANEL.diameter, SIDE);
}

#[test]
fn a_disc_holds_the_pixels_within_its_radius() {
    let disc = Target::Disc {
        center: Point { x: 100, y: 200 },
        radius: 48,
    };
    for (x, y, held) in [
        (100, 200, true),
        (148, 200, true),
        (149, 200, false),
        (52, 200, true),
        (51, 200, false),
        (100, 248, true),
        (100, 249, false),
        (133, 234, true),
        (134, 234, false),
    ] {
        assert_eq!(disc.contains(Point { x, y }), held, "{x}, {y}");
    }
    assert_eq!(disc.shortest_side(), 96);
    let held = every_pixel().filter(|point| disc.contains(*point)).count();
    let area = core::f64::consts::PI * 48.0 * 48.0;
    assert!((held as f64 - area).abs() < 60.0, "{held}");
}

#[test]
fn a_box_holds_its_columns_and_rows() {
    let rows = Target::Box {
        left: 10,
        top: 20,
        width: 150,
        height: 96,
    };
    for (x, y, held) in [
        (10, 20, true),
        (159, 115, true),
        (160, 115, false),
        (159, 116, false),
        (9, 20, false),
        (10, 19, false),
    ] {
        assert_eq!(rows.contains(Point { x, y }), held, "{x}, {y}");
    }
    assert_eq!(rows.shortest_side(), 96);
    let tall = Target::Box {
        left: 0,
        top: 0,
        width: 40,
        height: 300,
    };
    assert_eq!(tall.shortest_side(), 40);
    let far = Target::Box {
        left: u16::MAX,
        top: u16::MAX,
        width: u16::MAX,
        height: u16::MAX,
    };
    assert!(far.contains(Point {
        x: u16::MAX,
        y: u16::MAX
    }));
    assert!(!far.contains(Point { x: 0, y: 0 }));
}

#[test]
fn a_target_lies_on_the_panel_when_each_of_its_pixels_does() {
    let mut targets = Vec::new();
    for offset in [0_u16, 1, 2, 3, 5, 9, 17, 30, 60] {
        for radius in [1, 20, 48, 100, 232, 233, 234] {
            targets.push(Target::Disc {
                center: Point {
                    x: 233 - offset,
                    y: 232 + offset / 2,
                },
                radius,
            });
            targets.push(Target::Disc {
                center: Point {
                    x: 20 + offset * 3,
                    y: 233,
                },
                radius,
            });
        }
        targets.push(Target::Box {
            left: 68 - offset,
            top: 75 - offset,
            width: 330 + 2 * offset,
            height: 96,
        });
        targets.push(Target::Box {
            left: 200,
            top: offset,
            width: 60,
            height: 465 - offset,
        });
    }
    for (x, y) in [(127, 127), (339, 127), (127, 339), (339, 339)] {
        for radius in [80, 82, 84, 86, 90] {
            targets.push(Target::Disc {
                center: Point { x, y },
                radius,
            });
        }
    }
    targets.push(Target::Box {
        left: 0,
        top: 0,
        width: 0,
        height: 9,
    });
    targets.push(Target::Box {
        left: 0,
        top: 0,
        width: 9,
        height: 0,
    });
    for side in 160..=170 {
        targets.push(Target::Box {
            left: 233,
            top: 233,
            width: side,
            height: side,
        });
    }
    targets.push(Target::Box {
        left: 0,
        top: 0,
        width: 0,
        height: 0,
    });
    targets.push(Target::Box {
        left: 400,
        top: 200,
        width: 100,
        height: 20,
    });
    let (mut on, mut off) = (0, 0);
    for target in targets {
        let every = every_pixel()
            .filter(|point| target.contains(*point))
            .all(|point| PANEL.contains(point));
        let reaches_outside = match target {
            Target::Disc { center, radius } => {
                center.x < radius
                    || center.y < radius
                    || center.x + radius >= SIDE
                    || center.y + radius >= SIDE
            }
            Target::Box {
                left,
                top,
                width,
                height,
            } => left + width > SIDE || top + height > SIDE,
        };
        let expected = every && !reaches_outside;
        assert_eq!(target.lies_on(PANEL), expected, "{target:?}");
        on += usize::from(expected);
        off += usize::from(!expected);
    }
    assert!(on > 20 && off > 20, "{on} on and {off} off");
}

#[test]
fn every_ring_place_is_a_whole_target_clear_of_the_others() {
    for count in 0..=RING_SLOTS + 2 {
        let mut targets = filled(ring(count));
        assert_eq!(targets.len(), count.min(RING_SLOTS), "{count}");
        targets.push(RING_CENTER);
        assert_usable(&targets, &format!("ring of {count}"));
    }
    assert_eq!(RING_SLOTS, 8);
}

#[test]
fn ring_places_run_clockwise_from_the_top_at_one_distance() {
    for count in 1..=RING_SLOTS {
        let targets = filled(ring(count));
        let mut previous = -1.0;
        for (index, target) in targets.iter().enumerate() {
            let (x, y) = middle(*target);
            let turn = (x - MIDDLE)
                .atan2(MIDDLE - y)
                .rem_euclid(core::f64::consts::TAU);
            let expected = index as f64 / count as f64 * core::f64::consts::TAU;
            let away = (turn - expected).abs();
            assert!(
                away < 0.01 || (core::f64::consts::TAU - away) < 0.01,
                "{count}: place {index} at {turn:.3}"
            );
            assert!(turn > previous || index == 0, "{count}: place {index}");
            previous = turn;
            let distance = (x - MIDDLE).hypot(y - MIDDLE);
            assert!((distance - 165.0).abs() < 1.5, "{count}: {distance:.1}");
            assert!(matches!(target, Target::Disc { radius: 48, .. }));
        }
    }
    let (x, y) = middle(RING_CENTER);
    assert!((x - MIDDLE).abs() <= 0.5 && (y - MIDDLE).abs() <= 0.5);
    assert!(RING_CENTER.shortest_side() >= 2 * Target::SHORTEST_SIDE);
}

#[test]
fn grid_cells_fill_two_columns_row_by_row() {
    for count in 0..=GRID_CELLS + 2 {
        let targets = filled(grid(count));
        assert_eq!(targets.len(), count.min(GRID_CELLS), "{count}");
        assert_usable(&targets, &format!("grid of {count}"));
    }
    let places: Vec<(f64, f64)> = filled(grid(GRID_CELLS))
        .iter()
        .map(|target| middle(*target))
        .collect();
    for (index, (x, y)) in places.iter().enumerate() {
        let (column, row) = (index % 2, index / 2);
        assert_eq!(*x < MIDDLE, column == 0, "cell {index}");
        assert_eq!(*y, places[row * 2].1, "cell {index}");
        assert!(
            (x - MIDDLE).abs() == (places[0].0 - MIDDLE).abs(),
            "{index}"
        );
    }
    assert!(places[0].1 < places[2].1 && places[2].1 < places[4].1);
    assert_eq!(places[2].1, MIDDLE);
    assert_eq!(GRID_CELLS, 6);
}

#[test]
fn list_rows_stack_around_the_middle_row() {
    assert_usable(&LIST, "list");
    assert_eq!(LIST_ROWS, 3);
    let places = LIST.map(middle);
    assert!(places.iter().all(|(x, _)| *x == MIDDLE));
    assert!(places[0].1 < places[1].1 && places[1].1 < places[2].1);
    assert_eq!(places[1].1, MIDDLE);
    assert_eq!(places[1].1 - places[0].1, places[2].1 - places[1].1);
    let widths = LIST.map(|row| match row {
        Target::Box { width, .. } => width,
        Target::Disc { .. } => 0,
    });
    assert!(widths[1] > widths[0] && widths[0] == widths[2]);
}

#[test]
fn the_cells_of_a_page_hold_its_keys_in_order_and_the_page_change_in_the_sixth_cell() {
    let full = grid(GRID_CELLS);
    assert!(full.iter().all(Option::is_some));
    assert_eq!(Page::KEYS, GRID_CELLS - 1);
    for keys in 0..=Page::KEYS {
        let alone = page(keys, false);
        let with_more = page(keys, true);
        for index in 0..GRID_CELLS {
            let key = index < keys;
            assert_eq!(
                alone[index],
                if key { full[index] } else { None },
                "{keys} keys, cell {index}"
            );
            assert_eq!(
                with_more[index],
                if key || index == GRID_CELLS - 1 {
                    full[index]
                } else {
                    None
                },
                "{keys} keys and the page change, cell {index}"
            );
        }
    }
    assert_eq!(page(9, false), page(Page::KEYS, false));
    assert_eq!(page(9, true), page(Page::KEYS, true));
}

#[test]
fn the_row_places_of_a_list_surround_the_chosen_row() {
    let [above, middle, below] = LIST.map(Some);
    assert_eq!(list(3, 0), [None, middle, below]);
    assert_eq!(list(3, 1), [above, middle, below]);
    assert_eq!(list(3, 2), [above, middle, None]);
    assert_eq!(list(5, 2), [above, middle, below]);
    assert_eq!(list(1, 0), [None, middle, None]);
    assert_eq!(list(0, 0), [None; LIST_ROWS]);
    assert_eq!(
        list(3, 9),
        list(3, 2),
        "a chosen row past the last one counts as the last one"
    );
    assert_eq!(
        list(1, 1),
        [None, middle, None],
        "the row just past the only row counts as that row"
    );
    assert_eq!(list(1, 7), [None, middle, None]);
}

#[test]
fn a_hit_names_the_first_target_that_holds_the_pixel() {
    let ring = ring(RING_SLOTS);
    for (index, target) in ring.iter().flatten().enumerate() {
        let (x, y) = middle(*target);
        let pixel = Point {
            x: x as u16,
            y: y as u16,
        };
        assert_eq!(hit(&ring, pixel), Some(index));
    }
    let middle_pixel = Point { x: 233, y: 233 };
    assert_eq!(hit(&ring, middle_pixel), None);
    assert_eq!(hit(&[Some(RING_CENTER)], middle_pixel), Some(0));
    assert_eq!(hit(&[None, Some(RING_CENTER)], middle_pixel), Some(1));
    assert_eq!(
        hit(&[Some(RING_CENTER), Some(RING_CENTER)], middle_pixel),
        Some(0)
    );
    assert_eq!(hit(&[], middle_pixel), None);
    assert_eq!(hit(&ring, Point { x: 0, y: 0 }), None);
    assert_eq!(hit(&ring, Point { x: 9_000, y: 233 }), None);

    let cells = grid(GRID_CELLS);
    let mut held = [0_u32; GRID_CELLS];
    let mut free = 0_u32;
    for point in every_pixel() {
        match hit(&cells, point) {
            Some(index) => held[index] += 1,
            None => free += 1,
        }
    }
    assert!(
        held.iter()
            .all(|pixels| *pixels == held[0] && *pixels >= 96 * 96)
    );
    assert!(free > 0);
    assert_eq!(hit(&cells, Point { x: 233, y: 233 }), None);
}
