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

pub struct Location {
    x: f64,
    y: f64,
}
impl Location {
    #[must_use]
    pub fn point(&self) -> Option<Position> {
        let screen = -RADIUS..RADIUS;
        (screen.contains(&self.x) && screen.contains(&self.y)).then_some(Position {
            x: (self.x + RADIUS) as u16,
            y: (self.y + RADIUS) as u16,
        })
    }
    #[must_use]
    pub fn angle(&self) -> f64 {
        self.y.atan2(self.x).to_degrees()
    }
    #[must_use]
    pub fn hit(&self) -> Option<Hit> {
        let distance = self.x.hypot(self.y);
        if distance <= RADIUS
            && let Some(point) = self.point()
        {
            return Some(Hit::Screen(point));
        }
        (RADIUS..=CENTER)
            .contains(&distance)
            .then(|| Hit::Ring(self.angle()))
    }
}

#[must_use]
pub fn project(x: f64, y: f64, left: f64, top: f64, width: f64) -> Option<Location> {
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let scale = width / (CENTER * 2.0);
    let x = (x - left) / scale - CENTER;
    let y = (y - top) / scale - CENTER;
    (x.is_finite() && y.is_finite()).then_some(Location { x, y })
}
#[must_use]
pub fn hit(x: f64, y: f64, left: f64, top: f64, width: f64) -> Option<Hit> {
    project(x, y, left, top, width)?.hit()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Capture,
    Contact(Position),
    Move(Position),
    Lift,
    Turn(i8),
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Drag {
    active: Option<(i32, Hit)>,
    rest: f64,
}

pub const DETENT: f64 = 18.0;

impl Drag {
    pub fn start(&mut self, id: i32, hit: Hit) -> Option<Gesture> {
        if self.active.is_some() {
            return None;
        }
        self.active = Some((id, hit));
        self.rest = 0.0;
        Some(match hit {
            Hit::Screen(point) => Gesture::Contact(point),
            Hit::Ring(_) => Gesture::Capture,
        })
    }

    pub fn update(&mut self, id: i32, point: Option<Position>, angle: f64) -> Option<Gesture> {
        let (held, hit) = self.active?;
        if held != id {
            return None;
        }
        let Hit::Ring(start) = hit else {
            return point.map(Gesture::Move);
        };
        if !angle.is_finite() {
            return None;
        }
        self.active = Some((id, Hit::Ring(angle)));
        self.rest += (angle - start + 180.0).rem_euclid(360.0) - 180.0;
        let count = ((self.rest.abs() + 0.001) / DETENT)
            .floor()
            .copysign(self.rest) as i8;
        self.rest -= f64::from(count) * DETENT;
        (count != 0).then_some(Gesture::Turn(count))
    }

    pub fn release(&mut self, id: i32) -> Option<Gesture> {
        let (held, hit) = self.active?;
        if held != id {
            return None;
        }
        self.active = None;
        matches!(hit, Hit::Screen(_)).then_some(Gesture::Lift)
    }
}

#[must_use]
pub fn shortcut(key: &str, modified: bool) -> Option<&'static str> {
    if modified {
        return None;
    }
    Some(match key {
        "ArrowRight" | "ArrowUp" => "turn cw",
        "ArrowLeft" | "ArrowDown" => "turn ccw",
        "b" => "press boot",
        "p" => "press power",
        "t" => "tilt",
        "l" => "link",
        _ => return None,
    })
}

#[derive(Clone, Copy, Default)]
pub struct Controls {
    degrees: f64,
    detached: bool,
}
impl Controls {
    #[must_use]
    pub fn degrees(&self) -> f64 {
        self.degrees
    }
    fn rotate(&mut self, steps: f64) {
        self.degrees = (self.degrees + steps * DETENT) % 360.0;
    }
    pub fn press<'a>(&mut self, line: &'a str) -> &'a str {
        match line {
            "turn cw" => self.rotate(1.0),
            "turn ccw" => self.rotate(-1.0),
            "link" => {
                self.detached = !self.detached;
                return if self.detached {
                    "link down"
                } else {
                    "link up"
                };
            }
            _ => {}
        }
        line
    }
    pub fn wheel(&mut self, delta: f64, mode: u32) -> Option<String> {
        let movement = if mode == 0 {
            -delta / 100.0
        } else {
            -delta * 3.0
        };
        if !(movement as f32).is_finite() {
            return None;
        }
        self.rotate(movement);
        Some(format!("wheel {movement:.3}"))
    }
}

#[derive(Default, Clone, Copy)]
pub struct Moves(Option<Position>);

impl Position {
    #[must_use]
    pub fn line(self) -> String {
        format!("touch {} {}", self.x, self.y)
    }
}

impl Moves {
    pub fn hold(&mut self, point: Position) -> bool {
        self.0.replace(point).is_none()
    }
    pub fn flush(&mut self) -> Option<String> {
        self.0.take().map(Position::line)
    }
    pub fn lift(&mut self) -> &'static str {
        self.cancel();
        "lift"
    }
    pub fn cancel(&mut self) {
        self.0 = None;
    }
}

#[derive(Default)]
pub struct Outbox {
    busy: bool,
    waiting: std::collections::VecDeque<String>,
}
impl Outbox {
    pub fn submit(&mut self, line: String) -> Option<String> {
        if self.busy {
            self.waiting.push_back(line);
            return None;
        }
        self.busy = true;
        Some(line)
    }
    pub fn finish(&mut self) -> Option<String> {
        let line = self.waiting.pop_front();
        self.busy = line.is_some();
        line
    }
}

#[cfg(target_arch = "wasm32")]
mod dom;

pub struct Update {
    pub lines: Vec<String>,
    pub frame: Option<String>,
}

pub const SHOWN_LINES: usize = 300;

#[derive(serde::Deserialize)]
struct State {
    next: u64,
    frame: u64,
    lines: Vec<String>,
}

#[derive(Default)]
pub struct Feed {
    next: u64,
    frame: u64,
}
impl Feed {
    #[must_use]
    pub fn address(&self) -> String {
        format!("/state?from={}", self.next)
    }
    pub fn read(&mut self, text: &str) -> Option<Update> {
        let State {
            next,
            frame,
            mut lines,
        } = serde_json::from_str(text).ok()?;
        self.next = next;
        let changed = frame != self.frame;
        self.frame = frame;
        lines.drain(..lines.len().saturating_sub(SHOWN_LINES));
        Some(Update {
            lines,
            frame: changed.then(|| format!("/frame.png?frame={frame}")),
        })
    }
}
