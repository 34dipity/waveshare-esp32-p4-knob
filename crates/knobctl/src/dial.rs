use crate::client::Answer;
use device_core::host::{Dial, DialFault};
use std::fmt;

pub const LOWEST: i16 = 0;
pub const HIGHEST: i16 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialWordsFault {
    Usage(String),
    Dial(DialFault),
}

impl fmt::Display for DialWordsFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(problem) => formatter.write_str(problem),
            Self::Dial(fault) => write!(formatter, "the device takes no such dial: {fault:?}"),
        }
    }
}

impl std::error::Error for DialWordsFault {}

pub fn request(words: &[&str]) -> Result<Dial, DialWordsFault> {
    let usage = |problem: &str| DialWordsFault::Usage(problem.to_owned());
    let mut label = None;
    let mut numbers: [Option<i16>; 3] = [None; 3];
    let mut rest = words;
    while let [option, value, after @ ..] = rest {
        let place = match *option {
            "--label" => {
                if label.replace(*value).is_some() {
                    return Err(usage("dial takes --label once"));
                }
                rest = after;
                continue;
            }
            "--value" => 0,
            "--min" => 1,
            "--max" => 2,
            _ => return Err(usage("dial takes --label, --value, --min, and --max")),
        };
        let number = value.parse().map_err(|_| {
            usage("a value and a bound of a dial take whole numbers from -32768 to 32767")
        })?;
        if numbers
            .get_mut(place)
            .and_then(|slot| slot.replace(number))
            .is_some()
        {
            return Err(usage("dial takes each option once"));
        }
        rest = after;
    }
    if !rest.is_empty() {
        return Err(usage("each option of dial takes one word after it"));
    }
    let label = label.ok_or_else(|| usage("dial needs --label"))?;
    let [value, lowest, highest] = numbers;
    let lowest = lowest.unwrap_or(LOWEST);
    Dial::new(
        label.as_bytes(),
        lowest,
        highest.unwrap_or(HIGHEST),
        value.unwrap_or(lowest),
    )
    .map_err(DialWordsFault::Dial)
}

#[must_use]
pub fn line(answer: &Answer) -> Option<String> {
    match answer {
        Answer::Turned { clockwise, value } => Some(format!(
            "turn {} {value}",
            if *clockwise { "+1" } else { "-1" }
        )),
        Answer::Tapped { value } => Some(format!("tap {value}")),
        Answer::Welcome { .. }
        | Answer::Record { .. }
        | Answer::Action { .. }
        | Answer::Written { .. }
        | Answer::Refused { .. }
        | Answer::Kept
        | Answer::Forgotten
        | Answer::Opened
        | Answer::Taken { .. }
        | Answer::Updated
        | Answer::Shown
        | Answer::Closed => None,
    }
}
