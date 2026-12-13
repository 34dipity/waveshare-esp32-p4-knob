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

#[must_use]
pub fn hit(_x: f64, _y: f64, _left: f64, _top: f64, _width: f64) -> Option<Hit> {
    None
}
