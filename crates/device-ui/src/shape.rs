use core::ops::Range;

use crate::{
    canvas::{Canvas, Ink, SIDE, span},
    geometry::{Angle, Length, Position, Rectangle, Sweep},
};

const UNITS: i64 = Length::UNITS as i64;

struct Bounds {
    columns: Range<u16>,
    rows: Range<u16>,
}

impl Bounds {
    fn around(left: i64, top: i64, right: i64, bottom: i64) -> Self {
        let first = |edge: i64| clipped(edge.div_euclid(UNITS).saturating_sub(1));
        let end = |edge: i64| clipped(edge.div_euclid(UNITS).saturating_add(2));
        Self {
            columns: first(left)..end(right),
            rows: first(top)..end(bottom),
        }
    }
}

fn clipped(pixel: i64) -> u16 {
    u16::try_from(pixel.clamp(0, i64::from(SIDE))).unwrap_or(SIDE)
}

const fn units(length: Length) -> i64 {
    length.units() as i64
}

const fn place(position: Position) -> (i64, i64) {
    (units(position.x), units(position.y))
}

const UNIT: i64 = Angle::UNIT as i64;

const fn widened((across, down): (i32, i32)) -> (i64, i64) {
    (across as i64, down as i64)
}

const fn clockwise(from: (i64, i64), to: (i64, i64)) -> i64 {
    from.0 * to.1 - from.1 * to.0
}

const FADE: i64 = UNITS / 2;
const FULL: i64 = u8::MAX as i64;
const NO_INNER_EDGE: i64 = -(1 << 40);

const fn squared(across: i64, down: i64) -> u64 {
    across.unsigned_abs().pow(2) + down.unsigned_abs().pow(2)
}

fn reach(across: i64, down: i64) -> i64 {
    i64::try_from(squared(across, down).isqrt()).unwrap_or(i64::MAX)
}

const fn reaches(squared: u64, edge: i64) -> bool {
    edge <= 0 || squared >= edge.unsigned_abs().pow(2)
}

fn outside_band(squared: u64, inner: i64, outer: i64) -> i64 {
    if reaches(squared, outer + FADE) || !reaches(squared, inner - FADE + 1) {
        return FADE;
    }
    if !reaches(squared, outer + FADE - FULL + 1) && reaches(squared, inner - FADE + FULL) {
        return -FADE;
    }
    let from_center = i64::try_from(squared.isqrt()).unwrap_or(i64::MAX);
    (from_center - outer).max(inner - from_center)
}

fn paint(canvas: &mut Canvas<'_>, bounds: &Bounds, ink: Ink, outside: impl Fn(i64, i64) -> i64) {
    for row in bounds.rows.clone() {
        let lit = span(row);
        let columns = lit.start.max(bounds.columns.start)..lit.end.min(bounds.columns.end);
        let y = i64::from(row) * UNITS + UNITS / 2;
        for column in columns {
            let x = i64::from(column) * UNITS + UNITS / 2;
            let cover = UNITS / 2 - outside(x, y);
            if cover > 0 {
                let coverage = u8::try_from(cover).unwrap_or(u8::MAX);
                canvas.blend(i32::from(column), i32::from(row), ink, coverage);
            }
        }
    }
}

impl Canvas<'_> {
    pub fn disc(&mut self, center: Position, radius: Length, ink: Ink) {
        if radius <= Length::ZERO {
            return;
        }
        let radius = units(radius);
        let (x, y) = place(center);
        let bounds = Bounds::around(x - radius, y - radius, x + radius, y + radius);
        paint(self, &bounds, ink, |at_x, at_y| {
            outside_band(squared(at_x - x, at_y - y), NO_INNER_EDGE, radius)
        });
    }

    pub fn ring(&mut self, center: Position, radius: Length, thickness: Length, ink: Ink) {
        if thickness <= Length::ZERO {
            return;
        }
        let outer = units(radius);
        let inner = outer - units(thickness);
        if inner <= 0 {
            self.disc(center, radius, ink);
            return;
        }
        let (x, y) = place(center);
        let bounds = Bounds::around(x - outer, y - outer, x + outer, y + outer);
        paint(self, &bounds, ink, |at_x, at_y| {
            outside_band(squared(at_x - x, at_y - y), inner, outer)
        });
    }

    pub fn rounded_rectangle(&mut self, rectangle: Rectangle, corner: Length, ink: Ink) {
        let (left, top) = (units(rectangle.left), units(rectangle.top));
        let (width, height) = (units(rectangle.width), units(rectangle.height));
        if width <= 0 || height <= 0 {
            return;
        }
        let corner = units(corner).clamp(0, width.min(height) / 2);
        let bounds = Bounds::around(left, top, left + width, top + height);
        paint(self, &bounds, ink, |at_x, at_y| {
            let across = (2 * (at_x - left) - width).abs() - (width - 2 * corner);
            let down = (2 * (at_y - top) - height).abs() - (height - 2 * corner);
            let doubled = if across > 0 && down > 0 {
                reach(across, down)
            } else {
                across.max(down)
            };
            (doubled - 2 * corner).div_euclid(2)
        });
    }

    pub fn arc(
        &mut self,
        center: Position,
        radius: Length,
        thickness: Length,
        start: Angle,
        sweep: Sweep,
        ink: Ink,
    ) {
        if radius <= Length::ZERO || thickness <= Length::ZERO {
            return;
        }
        if sweep >= Sweep::TURN {
            self.ring(center, radius, thickness, ink);
            return;
        }
        let outer = units(radius);
        let half = units(thickness).min(outer) / 2;
        let middle = outer - half;
        let (x, y) = place(center);
        let (first, last) = (start.direction(), start.after(sweep).direction());
        let end = |(across, down): (i32, i32)| {
            (
                x + middle * i64::from(across) / UNIT,
                y + middle * i64::from(down) / UNIT,
            )
        };
        let (first_end, last_end) = (end(first), end(last));
        let wide = sweep.value() > Angle::TURN / 2;
        let bounds = Bounds::around(x - outer, y - outer, x + outer, y + outer);
        paint(self, &bounds, ink, |at_x, at_y| {
            let from_center = (at_x - x, at_y - y);
            let after_first = clockwise(widened(first), from_center) >= 0;
            let before_last = clockwise(from_center, widened(last)) >= 0;
            let within = if wide {
                after_first || before_last
            } else {
                after_first && before_last
            };
            if within && sweep > Sweep::NONE {
                let from_center = squared(from_center.0, from_center.1);
                outside_band(from_center, middle - half, middle + half)
            } else {
                let from_end = squared(at_x - first_end.0, at_y - first_end.1)
                    .min(squared(at_x - last_end.0, at_y - last_end.1));
                outside_band(from_end, NO_INNER_EDGE, half)
            }
        });
    }

    pub fn capsule(&mut self, from: Position, to: Position, thickness: Length, ink: Ink) {
        if thickness <= Length::ZERO {
            return;
        }
        let half = units(thickness) / 2;
        let (from_x, from_y) = place(from);
        let (to_x, to_y) = place(to);
        let (along_x, along_y) = (to_x - from_x, to_y - from_y);
        let length_squared = along_x * along_x + along_y * along_y;
        let length = reach(along_x, along_y);
        let bounds = Bounds::around(
            from_x.min(to_x) - half,
            from_y.min(to_y) - half,
            from_x.max(to_x) + half,
            from_y.max(to_y) + half,
        );
        paint(self, &bounds, ink, |at_x, at_y| {
            let (x, y) = (at_x - from_x, at_y - from_y);
            let along = x * along_x + y * along_y;
            if along <= 0 {
                outside_band(squared(x, y), NO_INNER_EDGE, half)
            } else if along >= length_squared {
                outside_band(squared(at_x - to_x, at_y - to_y), NO_INNER_EDGE, half)
            } else {
                (x * along_y - y * along_x).abs() / length - half
            }
        });
    }
}
