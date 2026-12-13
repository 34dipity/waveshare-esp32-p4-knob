use cst9217::{
    ATTEMPTS, Identity, REPORT_BYTES, REPORT_EXCHANGE, RESET, RETRY_WAIT_MS, Report, ReportFault,
    ResetStep, START, Step, report,
};
use std::io;
use vendor_trace::{CONTROLLER_SECTIONS, Trace};

const TRACE: &str = include_str!("../../../verification/vendor-trace/traces/cst9217.trace");
const PIN_SETUP: [&str; 2] = ["pin 26 input falling", "pin 27 output"];
const DECODE_ROWS: usize = 14 * 14 + 256 + 8 + 7 + 1;
const CONTACT_ROWS: usize = 14 * 14 + 16 + 6 + 1 + 1;
const RELEASE_ROWS: usize = 240 + 2;
const FAULT_ROWS: usize = 6;

fn fault(reason: impl Into<String>) -> io::Error {
    io::Error::other(reason.into())
}

fn section(name: &str) -> io::Result<Vec<&'static str>> {
    let trace = Trace::parse(TRACE).map_err(io::Error::other)?;
    trace
        .require(&CONTROLLER_SECTIONS)
        .map_err(io::Error::other)?;
    Ok(trace.section(name).map_err(io::Error::other)?.to_vec())
}

fn reset_line(step: &ResetStep) -> String {
    match step {
        ResetStep::Line { asserted: true } => "pin 27 low".to_owned(),
        ResetStep::Line { asserted: false } => "pin 27 high".to_owned(),
        ResetStep::Wait { ms } => format!("wait {ms}"),
    }
}

fn line(step: &Step) -> String {
    match step {
        Step::Wait { ms } => format!("wait {ms}"),
        Step::Write([first, second]) => format!("write 5a {first:02x} {second:02x}"),
        Step::Read { length } => format!("read 5a {length}"),
    }
}

fn lines(steps: &[Step]) -> Vec<String> {
    steps.iter().map(line).collect()
}

fn answer(line: &str) -> (&str, Option<&str>) {
    line.split_once(" = ")
        .map_or((line, None), |(read, bytes)| (read, Some(bytes)))
}

fn bytes<const N: usize>(text: &str) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    let mut digits = text.split(' ');
    for byte in &mut bytes {
        let pair = digits.next().ok_or_else(|| fault("too few bytes"))?;
        *byte = u8::from_str_radix(pair, 16).map_err(io::Error::other)?;
    }
    match digits.next() {
        Some(_) => Err(fault("too many bytes")),
        None => Ok(bytes),
    }
}

fn answers<const N: usize>(recorded: &[&str]) -> io::Result<Vec<[u8; N]>> {
    recorded
        .iter()
        .filter_map(|line| answer(line).1)
        .map(bytes)
        .collect()
}

fn repeated(lines: &[String], times: usize) -> Vec<String> {
    lines
        .iter()
        .cycle()
        .take(lines.len() * times)
        .cloned()
        .collect()
}

fn without_answers<'a>(recorded: &[&'a str]) -> Vec<&'a str> {
    recorded.iter().map(|line| answer(line).0).collect()
}

#[test]
fn the_start_sequence_equals_the_publisher_trace() -> io::Result<()> {
    let recorded = section("start")?;
    let mut expected: Vec<String> = PIN_SETUP.iter().map(|&line| line.to_owned()).collect();
    expected.extend(RESET.iter().map(reset_line));
    expected.extend(lines(&START));
    expected.push("result ok".to_owned());
    assert_eq!(without_answers(&recorded), expected);
    Ok(())
}

#[test]
fn the_start_sequence_reads_three_answers_of_four_bytes() -> io::Result<()> {
    let reads: Vec<&Step> = START
        .iter()
        .filter(|step| matches!(step, Step::Read { .. }))
        .collect();
    assert_eq!(reads, [&Step::Read { length: 4 }; 3]);
    let recorded = answers::<4>(&section("start")?)?;
    let answers: [[u8; 4]; 3] = recorded
        .try_into()
        .map_err(|_| fault("the start section doesn't hold three answers"))?;
    assert_eq!(
        Identity::read(&answers),
        Identity {
            check_code: [0x00; 4],
            width: 466,
            height: 466,
            project: 0x0000,
            chip: 0x9217,
        }
    );
    assert_eq!(
        Identity::read(&[
            [0x11, 0x22, 0x33, 0x44],
            [0x01, 0x02, 0x03, 0x04],
            [0x05, 0x06, 0x07, 0x08]
        ]),
        Identity {
            check_code: [0x11, 0x22, 0x33, 0x44],
            width: 0x0201,
            height: 0x0403,
            project: 0x0605,
            chip: 0x0807,
        }
    );
    Ok(())
}

#[test]
fn the_report_exchange_equals_the_publisher_trace() -> io::Result<()> {
    for (name, expected) in [
        ("report with a contact", Report::Contact { x: 100, y: 300 }),
        ("report with a release", Report::Released),
    ] {
        let recorded = section(name)?;
        assert_eq!(
            without_answers(&recorded)[..REPORT_EXCHANGE.len()],
            lines(&REPORT_EXCHANGE),
            "{name}"
        );
        assert_eq!(recorded.get(REPORT_EXCHANGE.len()), Some(&"result ok"));
        let read = answers::<REPORT_BYTES>(&recorded)?;
        assert_eq!(read.len(), 1, "{name}");
        assert_eq!(report(&read[0]), Ok(expected), "{name}");
    }
    assert_eq!(
        REPORT_EXCHANGE.last(),
        Some(&Step::Read {
            length: u8::try_from(REPORT_BYTES).map_err(io::Error::other)?
        })
    );
    Ok(())
}

#[test]
fn every_decode_row_matches_the_publisher_driver() -> io::Result<()> {
    let recorded = section("decode")?;
    let (mut contacts, mut releases, mut faults) = (0, 0, 0);
    for row in &recorded {
        let rest = row
            .strip_prefix("report ")
            .ok_or_else(|| fault(format!("unexpected line: {row}")))?;
        let (bytes_text, outcome) = rest.split_at(REPORT_BYTES * 3 - 1);
        let read: [u8; REPORT_BYTES] = bytes(bytes_text)?;
        let (stored, _) = outcome
            .split_once(" returned ")
            .ok_or_else(|| fault(format!("no returned state: {row}")))?;
        let expected = match stored
            .split_once(" stored ")
            .ok_or_else(|| fault(format!("no stored state: {row}")))?
        {
            (" ok", "none") => {
                releases += 1;
                Ok(Report::Released)
            }
            (" ok", position) => {
                let (x, y) = position
                    .split_once(' ')
                    .ok_or_else(|| fault(format!("no position: {row}")))?;
                contacts += 1;
                Ok(Report::Contact {
                    x: x.parse().map_err(io::Error::other)?,
                    y: y.parse().map_err(io::Error::other)?,
                })
            }
            (" invalid-response", "none") => {
                faults += 1;
                Err(ReportFault::Acknowledge(read[6]))
            }
            _ => return Err(fault(format!("unexpected outcome: {row}"))),
        };
        assert_eq!(report(&read), expected, "{row}");
    }
    assert_eq!(recorded.len(), DECODE_ROWS);
    assert_eq!(
        (contacts, releases, faults),
        (CONTACT_ROWS, RELEASE_ROWS, FAULT_ROWS)
    );
    Ok(())
}

#[test]
fn a_wrong_acknowledge_byte_says_nothing_where_the_publisher_keeps_the_contact() -> io::Result<()> {
    let recorded = section("report with a wrong acknowledge byte after a contact")?;
    let read = answers::<REPORT_BYTES>(&recorded)?;
    assert_eq!(read.len(), 1);
    assert_eq!(report(&read[0]), Err(ReportFault::Acknowledge(0x00)));
    assert_eq!(
        recorded[REPORT_EXCHANGE.len()..],
        [
            "result invalid response",
            "state stored 100 300 returned 366 166"
        ]
    );
    Ok(())
}

#[test]
fn the_retry_numbers_equal_the_publisher_trace() -> io::Result<()> {
    let exchange = lines(&REPORT_EXCHANGE);
    let retry = format!("wait {RETRY_WAIT_MS}");
    let failed_write = [format!("{} failed", exchange[0]), retry.clone()];
    let failed_read = [
        exchange[0].clone(),
        exchange[1].clone(),
        format!("{} failed", exchange[2]),
        retry,
    ];

    let recorded = without_answers(&section("report after one failed write")?);
    assert_eq!(recorded[..2], failed_write);
    assert_eq!(recorded[2..5], exchange);
    let recorded = without_answers(&section("report after one failed read")?);
    assert_eq!(recorded[..4], failed_read);
    assert_eq!(recorded[4..7], exchange);

    let attempts = usize::from(ATTEMPTS);
    let recorded = section("report with a silent bus")?;
    assert_eq!(recorded[..2 * attempts], repeated(&failed_write, attempts));
    assert_eq!(recorded[2 * attempts], "pin 27 low");
    let recorded = section("report with failed reads")?;
    assert_eq!(recorded[..4 * attempts], repeated(&failed_read, attempts));
    assert_eq!(recorded[4 * attempts], "pin 27 low");
    let recorded = section("start with a silent bus")?;
    let command_mode = [
        format!("{} failed", line(&START[0])),
        failed_write[1].clone(),
    ];
    assert_eq!(
        recorded[6..6 + 2 * attempts],
        repeated(&command_mode, attempts)
    );
    assert_eq!(recorded[6 + 2 * attempts], "pin 27 released");
    Ok(())
}

#[test]
fn a_failed_report_keeps_the_contact_in_the_publisher_driver() -> io::Result<()> {
    for name in ["report with a silent bus", "report with failed reads"] {
        let recorded = section(name)?;
        assert_eq!(
            recorded[recorded.len() - 2..],
            ["result fail", "state stored 100 300 returned 366 166"],
            "{name}"
        );
    }
    Ok(())
}
