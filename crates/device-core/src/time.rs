#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Micros(pub u64);

impl Micros {
    #[must_use]
    pub const fn forward_since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}
