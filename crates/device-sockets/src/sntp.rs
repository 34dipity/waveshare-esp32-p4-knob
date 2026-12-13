use std::time::Duration;
pub struct Query([u8; 48]);
impl Query {
    pub fn new(_: u64) -> Option<Self> {
        Some(Self([0; 48]))
    }
    pub fn bytes(&self) -> &[u8; 48] {
        &self.0
    }
    pub fn answer(&self, _: &[u8]) -> Option<Duration> {
        None
    }
}
