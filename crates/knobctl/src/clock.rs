use host_link::message::Offset;

const SECONDS_PER_DAY: i64 = 86_400;

#[must_use]
pub fn sent_line(seconds: u64, offset: Offset) -> String {
    let minutes = i64::from(offset.minutes());
    let universal = i64::try_from(seconds).unwrap_or(i64::MAX);
    let of_day = universal
        .saturating_add(minutes * 60)
        .rem_euclid(SECONDS_PER_DAY);
    let sign = if minutes < 0 { '-' } else { '+' };
    format!(
        "the device keeps {:02}:{:02}:{:02} at UTC{sign}{:02}:{:02}",
        of_day / 3_600,
        of_day / 60 % 60,
        of_day % 60,
        minutes.abs() / 60,
        minutes.abs() % 60
    )
}
