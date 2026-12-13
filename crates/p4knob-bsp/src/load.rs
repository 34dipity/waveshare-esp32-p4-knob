#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleReading {
    pub at_us: u64,
    pub idle_us: u64,
}

#[must_use]
pub fn idle_permille(earlier: IdleReading, later: IdleReading) -> Option<u16> {
    let elapsed = later
        .at_us
        .checked_sub(earlier.at_us)
        .filter(|us| *us > 0)?;
    let idle = later.idle_us.checked_sub(earlier.idle_us)?.min(elapsed);
    let permille = u128::from(idle) * 1_000 / u128::from(elapsed);
    u16::try_from(permille).ok()
}
