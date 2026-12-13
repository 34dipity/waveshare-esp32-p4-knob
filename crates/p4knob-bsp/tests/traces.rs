use device_core::{input::contact::Point, layout::PANEL};
use p4knob_bsp::{
    bus,
    contact::point,
    pins::{
        AMPLIFIER_ENABLE, AMPLIFIER_ENABLED, CONTROLLER_HAS_REPORT, CONTROLLER_IN_RESET,
        CONTROLLER_INTERRUPT, CONTROLLER_RESET, Level, PANEL_IN_RESET, PANEL_RESET,
    },
};
use std::io;
use vendor_trace::{CODEC_SECTIONS, CONTROLLER_SECTIONS, PANEL_SECTIONS, Trace};

const PANEL_TRACE: &str = include_str!("../../../verification/vendor-trace/traces/co5300.trace");
const CONTROLLER_TRACE: &str =
    include_str!("../../../verification/vendor-trace/traces/cst9217.trace");
const PLAYBACK_TRACE: &str = include_str!("../../../verification/vendor-trace/traces/es8389.trace");
const INPUT_TRACE: &str = include_str!("../../../verification/vendor-trace/traces/es7210.trace");
const LAST: u16 = PANEL.diameter - 1;

fn section(text: &'static str, required: &[&str], name: &str) -> io::Result<Vec<&'static str>> {
    let trace = Trace::parse(text).map_err(io::Error::other)?;
    trace.require(required).map_err(io::Error::other)?;
    Ok(trace.section(name).map_err(io::Error::other)?.to_vec())
}

const fn level(level: Level) -> &'static str {
    match level {
        Level::Low => "low",
        Level::High => "high",
    }
}

const fn edge_into(level: Level) -> &'static str {
    match level {
        Level::Low => "falling",
        Level::High => "rising",
    }
}

#[test]
fn the_panel_reset_line_follows_the_publisher_trace() -> io::Result<()> {
    let pin = PANEL_RESET.pin.number();
    let create = section(PANEL_TRACE, &PANEL_SECTIONS, "create")?;
    assert_eq!(create.first(), Some(&format!("pin {pin} output").as_str()));
    let reset = section(PANEL_TRACE, &PANEL_SECTIONS, "reset")?;
    let pulse: Vec<&str> = reset
        .iter()
        .copied()
        .filter(|line| line.starts_with("pin "))
        .collect();
    let (running, held) = match PANEL_IN_RESET {
        Level::Low => (Level::High, Level::Low),
        Level::High => (Level::Low, Level::High),
    };
    assert_eq!(
        pulse,
        [
            format!("pin {pin} {}", level(running)),
            format!("pin {pin} {}", level(held)),
            format!("pin {pin} {}", level(running)),
        ]
    );
    Ok(())
}

#[test]
fn the_controller_lines_and_the_bus_follow_the_publisher_trace() -> io::Result<()> {
    let start = section(CONTROLLER_TRACE, &CONTROLLER_SECTIONS, "start")?;
    let interrupt = CONTROLLER_INTERRUPT.pin.number();
    let reset = CONTROLLER_RESET.pin.number();
    assert_eq!(
        start[..3],
        [
            format!("pin {interrupt} input {}", edge_into(CONTROLLER_HAS_REPORT)),
            format!("pin {reset} output"),
            format!("pin {reset} {}", level(CONTROLLER_IN_RESET)),
        ]
    );
    let channel = section(CONTROLLER_TRACE, &CONTROLLER_SECTIONS, "channel")?;
    assert_eq!(
        channel.first(),
        Some(
            &format!(
                "device {:02x} {}",
                bus::CAPACITIVE_CONTROLLER.address.value(),
                bus::HERTZ
            )
            .as_str()
        )
    );
    Ok(())
}

#[test]
fn the_playback_codec_address_and_the_amplifier_line_follow_the_publisher_trace() -> io::Result<()>
{
    let channel = section(PLAYBACK_TRACE, &CODEC_SECTIONS, "channel")?;
    assert_eq!(
        channel.first(),
        Some(
            &format!(
                "device {:02x} {}",
                bus::AUDIO_OUTPUT.address.value(),
                bus::HERTZ
            )
            .as_str()
        )
    );
    let pin = AMPLIFIER_ENABLE.pin.number();
    for state in ["clear", "set"] {
        let open = section(
            PLAYBACK_TRACE,
            &CODEC_SECTIONS,
            &format!("open over {state} registers"),
        )?;
        assert_eq!(
            open[..2],
            [
                format!("pin {pin} output"),
                format!("pin {pin} {}", level(AMPLIFIER_ENABLED.when(false))),
            ],
            "{state}"
        );
        let switches = |name: &str| -> io::Result<Vec<&str>> {
            Ok(section(
                PLAYBACK_TRACE,
                &CODEC_SECTIONS,
                &format!("{name} over {state} registers"),
            )?
            .into_iter()
            .filter(|line| line.starts_with("pin "))
            .collect())
        };
        assert_eq!(
            switches("start")?,
            [format!("pin {pin} {}", level(AMPLIFIER_ENABLED.when(true)))],
            "{state}"
        );
        assert_eq!(
            switches("stop")?,
            [format!(
                "pin {pin} {}",
                level(AMPLIFIER_ENABLED.when(false))
            )],
            "{state}"
        );
    }
    Ok(())
}

#[test]
fn the_input_codec_address_and_the_bus_rate_follow_the_publisher_trace() -> io::Result<()> {
    let channel = section(INPUT_TRACE, &CODEC_SECTIONS, "channel")?;
    assert_eq!(
        channel,
        [
            format!(
                "device {:02x} {}",
                bus::AUDIO_INPUT.address.value(),
                bus::HERTZ
            ),
            "result ok".to_owned(),
        ]
    );
    for state in ["clear", "set"] {
        let open = section(
            INPUT_TRACE,
            &CODEC_SECTIONS,
            &format!("open over {state} registers"),
        )?;
        let address = format!("{:02x}", bus::AUDIO_INPUT.address.value());
        assert!(
            open.iter()
                .filter(|line| *line != &"result ok")
                .all(|line| line.split(' ').nth(1) == Some(address.as_str())),
            "{state}: every transfer goes to the input codec"
        );
    }
    Ok(())
}

#[test]
fn a_controller_position_mirrors_onto_the_panel() {
    assert_eq!(point(0, 0), Some(Point { x: LAST, y: LAST }));
    assert_eq!(point(LAST, LAST), Some(Point { x: 0, y: 0 }));
    assert_eq!(point(100, 300), Some(Point { x: 365, y: 165 }));
    assert_eq!(point(LAST, 0), Some(Point { x: 0, y: LAST }));
    for position in 0..=LAST {
        assert_eq!(
            point(position, 7),
            Some(Point {
                x: LAST - position,
                y: LAST - 7
            })
        );
        assert_eq!(
            point(7, position),
            Some(Point {
                x: LAST - 7,
                y: LAST - position
            })
        );
    }
}

#[test]
fn a_position_past_the_panel_yields_no_point() {
    for position in PANEL.diameter..=u16::MAX {
        assert_eq!(point(position, 7), None, "{position}");
        assert_eq!(point(7, position), None, "{position}");
        assert_eq!(point(position, position), None, "{position}");
    }
}

#[test]
fn the_publisher_layer_lands_one_pixel_past_each_mirrored_point() -> io::Result<()> {
    let decode = section(CONTROLLER_TRACE, &CONTROLLER_SECTIONS, "decode")?;
    let number = |text: &str| text.parse::<u16>().map_err(io::Error::other);
    let (mut inside, mut outside) = (0, 0);
    for row in decode {
        let Some((stored, returned)) = row
            .split_once(" stored ")
            .and_then(|(_, state)| state.split_once(" returned "))
            .filter(|(stored, _)| *stored != "none")
        else {
            continue;
        };
        let pair = |text: &'static str| {
            text.split_once(' ')
                .ok_or_else(|| io::Error::other(format!("no position: {row}")))
        };
        let (x, y) = pair(stored)?;
        let (x, y) = (number(x)?, number(y)?);
        let (returned_x, returned_y) = pair(returned)?;
        let (returned_x, returned_y) = (number(returned_x)?, number(returned_y)?);
        match point(x, y) {
            Some(mirrored) => {
                assert!(x <= LAST && y <= LAST, "{row}");
                assert!(PANEL.diameter > mirrored.x && PANEL.diameter > mirrored.y);
                assert_eq!((returned_x, returned_y), (mirrored.x + 1, mirrored.y + 1));
                inside += 1;
            }
            None => {
                assert!(x > LAST || y > LAST, "{row}");
                outside += 1;
            }
        }
    }
    assert_eq!((inside, outside), (124, 96));
    Ok(())
}
