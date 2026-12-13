use co5300::{
    Brightness, Command, DISPLAY_OFF, DISPLAY_ON, RESET, ResetStep, START_STEPS, Step, start,
};
use std::io;
use vendor_trace::{PANEL_SECTIONS, Trace};

const TRACE: &str = include_str!("../../../verification/vendor-trace/traces/co5300.trace");
const BRIGHTNESS: u8 = 0x51;

fn trace() -> io::Result<Trace<'static>> {
    let trace = Trace::parse(TRACE).map_err(io::Error::other)?;
    trace.require(&PANEL_SECTIONS).map_err(io::Error::other)?;
    Ok(trace)
}

fn section(name: &str) -> io::Result<Vec<&'static str>> {
    Ok(trace()?.section(name).map_err(io::Error::other)?.to_vec())
}

fn written(command: &Command) -> String {
    command
        .parameters()
        .iter()
        .fold(format!("write {:02x}", command.opcode()), |line, byte| {
            format!("{line} {byte:02x}")
        })
}

fn reset_line(step: &ResetStep) -> String {
    match step {
        ResetStep::Line { asserted: true } => "pin 29 low".to_owned(),
        ResetStep::Line { asserted: false } => "pin 29 high".to_owned(),
        ResetStep::Wait { ms } => format!("wait {ms}"),
    }
}

fn line(step: &Step) -> String {
    match step {
        Step::Wait { ms } => format!("wait {ms}"),
        Step::Read { opcode, length } => format!("read {opcode:02x} {length}"),
        Step::Write(command) => written(command),
        Step::Stream => "stream".to_owned(),
    }
}

fn lines(steps: &[Step]) -> Vec<String> {
    steps.iter().map(line).collect()
}

fn without_answer(line: &str) -> &str {
    line.split_once(" = ").map_or(line, |(read, _)| read)
}

#[test]
fn the_reset_sequence_equals_the_publisher_trace() -> io::Result<()> {
    let mut expected: Vec<String> = RESET.iter().map(reset_line).collect();
    expected.push("result ok".to_owned());
    assert_eq!(section("reset")?, expected);
    Ok(())
}

#[test]
fn the_start_sequence_at_full_brightness_equals_the_publisher_trace() -> io::Result<()> {
    let recorded: Vec<&str> = section("start")?.into_iter().map(without_answer).collect();
    let mut expected = lines(&start(Brightness::FULL));
    expected.push("result ok".to_owned());
    assert_eq!(recorded, expected);
    Ok(())
}

#[test]
fn the_start_sequence_carries_the_chosen_brightness_and_changes_nothing_else() {
    let full = start(Brightness::FULL);
    let position = full
        .iter()
        .position(|step| matches!(step, Step::Write(command) if command.opcode() == BRIGHTNESS));
    assert_eq!(position, Some(11));
    for percent in 0..=100 {
        let brightness = Brightness::percent(percent);
        assert!(brightness.is_some(), "{percent}");
        let Some(brightness) = brightness else {
            continue;
        };
        let steps = start(brightness);
        for (index, (step, at_full)) in steps.iter().zip(&full).enumerate() {
            if Some(index) == position {
                assert_eq!(*step, Step::Write(brightness.command()), "{percent}");
            } else {
                assert_eq!(step, at_full, "{percent} at step {index}");
            }
        }
    }
}

#[test]
fn the_start_sequence_ends_with_the_pixel_stream() {
    let steps = start(Brightness::FULL);
    assert_eq!(steps.len(), START_STEPS);
    assert_eq!(steps.last(), Some(&Step::Stream));
    assert_eq!(
        steps.iter().filter(|step| **step == Step::Stream).count(),
        1
    );
    assert_eq!(
        steps.first(),
        Some(&Step::Read {
            opcode: 0x04,
            length: 3
        })
    );
}

#[test]
fn the_publisher_stops_the_start_at_the_first_step_that_fails() -> io::Result<()> {
    let expected = lines(&start(Brightness::FULL));
    for (name, failed_step) in [
        ("start with a failed identity read", 0),
        ("start with a failed write", 1),
    ] {
        let recorded = section(name)?;
        let (result, steps) = recorded
            .split_last()
            .ok_or_else(|| io::Error::other("empty section"))?;
        assert_eq!(*result, "result fail", "{name}");
        assert_eq!(steps.len(), failed_step + 1, "{name}");
        for (index, step) in steps.iter().enumerate() {
            let step = without_answer(step);
            if index == failed_step {
                assert_eq!(step, format!("{} failed", expected[index]), "{name}");
            } else {
                assert_eq!(step, expected[index], "{name}");
            }
        }
    }
    Ok(())
}

#[test]
fn every_brightness_equals_the_publisher_trace() -> io::Result<()> {
    let recorded = section("brightness")?;
    let mut rows = recorded.iter();
    let mut accepted = 0_u16;
    let mut refused = Vec::new();
    while let Some(row) = rows.next() {
        let percent: u8 = row
            .strip_prefix("percent ")
            .and_then(|text| text.parse().ok())
            .ok_or_else(|| io::Error::other(format!("unexpected line: {row}")))?;
        match (Brightness::percent(percent), rows.next().copied()) {
            (Some(brightness), Some(write)) => {
                assert_eq!(write, written(&brightness.command()), "{percent}");
                assert_eq!(brightness.command().opcode(), BRIGHTNESS);
                assert_eq!(brightness.command().parameters(), [brightness.level()]);
                assert_eq!(rows.next().copied(), Some("result ok"), "{percent}");
                assert_eq!(u16::from(percent), accepted, "percentages rise by one");
                accepted += 1;
            }
            (None, Some(result)) => {
                assert_eq!(result, "result invalid argument", "{percent}");
                refused.push(percent);
            }
            (_, None) => return Err(io::Error::other("the section ends inside a row")),
        }
    }
    assert_eq!(accepted, 101);
    assert_eq!(refused, [101, 178, 255]);
    Ok(())
}

#[test]
fn a_brightness_holds_up_to_one_hundred_percent() {
    assert_eq!(Brightness::percent(100), Some(Brightness::FULL));
    assert_eq!(Brightness::FULL.level(), 255);
    assert_eq!(Brightness::percent(0).map(Brightness::level), Some(0));
    assert_eq!(Brightness::percent(50).map(Brightness::level), Some(127));
    for percent in 101..=u8::MAX {
        assert_eq!(Brightness::percent(percent), None, "{percent}");
    }
    let levels: Vec<u8> = (0..=100)
        .filter_map(Brightness::percent)
        .map(Brightness::level)
        .collect();
    assert_eq!(levels.len(), 101);
    assert!(levels.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn the_display_commands_equal_the_publisher_trace_of_the_serial_transport() -> io::Result<()> {
    let recorded = section("display on the serial transport")?;
    let after = |label: &str| {
        recorded
            .iter()
            .position(|line| *line == label)
            .and_then(|index| recorded.get(index + 1..index + 3))
            .map(<[&str]>::to_vec)
    };
    assert_eq!(
        after("display on"),
        Some(Vec::from([written(&DISPLAY_ON).as_str(), "result ok"]))
    );
    assert_eq!(
        after("display off"),
        Some(Vec::from([written(&DISPLAY_OFF).as_str(), "result ok"]))
    );
    assert!(DISPLAY_ON.parameters().is_empty());
    assert!(DISPLAY_OFF.parameters().is_empty());
    assert_ne!(DISPLAY_ON, DISPLAY_OFF);
    Ok(())
}

#[test]
fn the_publisher_driver_adds_no_display_switch_on_the_display_link() -> io::Result<()> {
    assert_eq!(
        section("display switch of the driver on the display link")?,
        ["display switch absent"]
    );
    Ok(())
}
