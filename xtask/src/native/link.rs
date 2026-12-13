use std::collections::BTreeSet;
pub fn check<'a>(
    _compiled: &BTreeSet<String>,
    _names: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    Ok(())
}
