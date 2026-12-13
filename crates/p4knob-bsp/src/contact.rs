use device_core::{input::contact::Point, layout::PANEL};

#[must_use]
pub const fn point(x: u16, y: u16) -> Option<Point> {
    let last = PANEL.diameter - 1;
    if x > last || y > last {
        return None;
    }
    Some(Point {
        x: last - x,
        y: last - y,
    })
}
