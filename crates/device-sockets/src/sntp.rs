use std::time::Duration;

const EPOCH: u64 = 2_208_988_800;
pub struct Query([u8; 48]);

impl Query {
    #[must_use]
    pub fn new(token: u64) -> Option<Self> {
        if token == 0 {
            return None;
        }
        let mut data = [0; 48];
        data[0] = 0x23;
        data[40..].copy_from_slice(&token.to_be_bytes());
        Some(Self(data))
    }
    #[must_use]
    pub fn bytes(&self) -> &[u8; 48] {
        &self.0
    }
    #[must_use]
    pub fn answer(&self, answer: &[u8]) -> Option<Duration> {
        let head = answer.get(..48)?;
        if head[0] >> 6 == 3
            || !matches!(head[0] & 0x3f, 0x1c | 0x24)
            || !(1..=15).contains(&head[1])
            || head[24..32] != self.0[40..]
            || head[32..40] == [0; 8]
            || head[40..48] == [0; 8]
        {
            return None;
        }
        let raw = u64::from(u32::from_be_bytes(head[40..44].try_into().ok()?));
        let fraction = u64::from(u32::from_be_bytes(head[44..48].try_into().ok()?));
        let unfolded = if raw < 1 << 31 { (1 << 32) + raw } else { raw };
        let nanos = (fraction * 1_000_000_000) >> 32;
        Some(Duration::new(unfolded.checked_sub(EPOCH)?, nanos as u32))
    }
}

pub fn synchronize(
    _: &[(&str, u16)],
    _: Duration,
    _: impl Fn() -> Duration,
) -> std::io::Result<Duration> {
    Err(std::io::ErrorKind::Unsupported.into())
}
