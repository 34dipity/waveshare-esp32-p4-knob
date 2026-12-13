use device_core::input::contact::Point;
use device_preview::image::SIDE;

#[derive(Clone, Copy)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

impl Viewport {
    pub fn touch(&self, x: f64, y: f64) -> Option<Point> {
        device_preview::input::point(x as f32, y as f32)
    }
    pub fn draw(&self, panel: &[u32], buffer: &mut [u32]) -> bool {
        let _ = SIDE;
        if panel.len() != buffer.len() {
            return false;
        }
        buffer.copy_from_slice(panel);
        true
    }
}
