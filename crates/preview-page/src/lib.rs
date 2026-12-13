#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Screen(Position),
    Ring(f64),
}

const CENTER: f64 = 280.0;
const RADIUS: f64 = 233.0;

#[must_use]
pub fn hit(x: f64, y: f64, left: f64, top: f64, width: f64) -> Option<Hit> {
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let scale = width / (CENTER * 2.0);
    let x = (x - left) / scale - CENTER;
    let y = (y - top) / scale - CENTER;
    let distance = x.hypot(y);
    if distance <= RADIUS && x < RADIUS && y < RADIUS {
        return Some(Hit::Screen(Position {
            x: (x + RADIUS) as u16,
            y: (y + RADIUS) as u16,
        }));
    }
    (RADIUS..=CENTER)
        .contains(&distance)
        .then(|| Hit::Ring(y.atan2(x).to_degrees()))
}
