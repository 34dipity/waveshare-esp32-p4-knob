use crate::{
    angle::Angle,
    input::{
        contact::{Panel, Point},
        target::Target,
    },
};

pub const PANEL: Panel = Panel { diameter: 466 };
pub const RING_SLOTS: usize = 8;
pub const GRID_CELLS: usize = 6;
pub const LIST_ROWS: usize = 3;

const MIDDLE: u16 = PANEL.diameter / 2;
const RING_RADIUS: i32 = 165;
const RING_PLACE_RADIUS: u16 = Target::SHORTEST_SIDE / 2;
const ROW_PITCH: u16 = Target::SHORTEST_SIDE + Target::GAP;
const ROW_TOPS: [u16; 3] = [
    MIDDLE - Target::SHORTEST_SIDE / 2 - ROW_PITCH,
    MIDDLE - Target::SHORTEST_SIDE / 2,
    MIDDLE - Target::SHORTEST_SIDE / 2 + ROW_PITCH,
];
const CELL_WIDTH: u16 = 150;
const OUTER_ROW_WIDTH: u16 = 330;
const MIDDLE_ROW_WIDTH: u16 = 400;

pub const RING_CENTER: Target = Target::Disc {
    center: Point {
        x: MIDDLE,
        y: MIDDLE,
    },
    radius: 100,
};

pub const LIST: [Target; LIST_ROWS] = [
    row(ROW_TOPS[0], OUTER_ROW_WIDTH),
    row(ROW_TOPS[1], MIDDLE_ROW_WIDTH),
    row(ROW_TOPS[2], OUTER_ROW_WIDTH),
];

const fn row(top: u16, width: u16) -> Target {
    Target::Box {
        left: MIDDLE - width / 2,
        top,
        width,
        height: Target::SHORTEST_SIDE,
    }
}

#[must_use]
pub const fn list(count: usize, chosen: usize) -> [Option<Target>; LIST_ROWS] {
    if count == 0 {
        return [None; LIST_ROWS];
    }
    let chosen = if chosen < count { chosen } else { count - 1 };
    let [above, middle, below] = LIST;
    [
        if chosen > 0 { Some(above) } else { None },
        Some(middle),
        if chosen + 1 < count {
            Some(below)
        } else {
            None
        },
    ]
}

#[must_use]
pub const fn pixel_at(offset: i32) -> u16 {
    let doubled = PANEL.diameter as i32 + 2 * offset / Angle::UNIT;
    let pixel = if doubled % 2 == 0 && doubled > PANEL.diameter as i32 {
        doubled / 2 - 1
    } else {
        doubled.div_euclid(2)
    };
    pixel as u16
}

#[must_use]
pub fn ring(count: usize) -> [Option<Target>; RING_SLOTS] {
    let shown = count.min(RING_SLOTS);
    let mut places = [None; RING_SLOTS];
    for (index, place) in places.iter_mut().enumerate().take(shown) {
        let steps = Angle::TURN as usize * index / shown;
        let (across, down) = Angle::steps(steps as i32).direction();
        *place = Some(Target::Disc {
            center: Point {
                x: pixel_at(RING_RADIUS * across),
                y: pixel_at(RING_RADIUS * down),
            },
            radius: RING_PLACE_RADIUS,
        });
    }
    places
}

#[must_use]
pub fn grid(count: usize) -> [Option<Target>; GRID_CELLS] {
    let lefts = [
        MIDDLE - Target::GAP / 2 - CELL_WIDTH,
        MIDDLE + Target::GAP / 2,
    ];
    let mut cells = [None; GRID_CELLS];
    for (index, cell) in cells.iter_mut().enumerate().take(count) {
        *cell = Some(Target::Box {
            left: lefts[index % 2],
            top: ROW_TOPS[index / 2],
            width: CELL_WIDTH,
            height: Target::SHORTEST_SIDE,
        });
    }
    cells
}

#[must_use]
pub fn page(keys: usize, more: bool) -> [Option<Target>; GRID_CELLS] {
    let last = GRID_CELLS - 1;
    let full = grid(GRID_CELLS);
    let mut cells = [None; GRID_CELLS];
    for (cell, held) in cells.iter_mut().zip(full).take(keys.min(last)) {
        *cell = held;
    }
    if more {
        cells[last] = full[last];
    }
    cells
}

#[must_use]
pub fn hit(targets: &[Option<Target>], point: Point) -> Option<usize> {
    targets
        .iter()
        .position(|target| target.is_some_and(|target| target.contains(point)))
}
