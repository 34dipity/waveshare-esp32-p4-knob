use es7210::{FORMAT, OPEN, START, STOP, Step, updated};
use std::io;
use vendor_trace::{CODEC_SECTIONS, Trace};

const TRACE: &str = include_str!("../../../verification/vendor-trace/traces/es7210.trace");
const STATES: [(&str, u8); 2] = [("clear", 0x00), ("set", 0xFF)];
const SEQUENCES: [(&str, &[Step]); 4] = [
    ("open", &OPEN),
    ("format", &FORMAT),
    ("start", &START),
    ("stop", &STOP),
];

const CLOCK_OFF: u8 = 0x01;
const SILENCE: [u8; 2] = [0x15, 0x14];
const SILENT: u8 = 0x03;

fn section(name: &str) -> io::Result<Vec<&'static str>> {
    let trace = Trace::parse(TRACE).map_err(io::Error::other)?;
    trace.require(&CODEC_SECTIONS).map_err(io::Error::other)?;
    Ok(trace.section(name).map_err(io::Error::other)?.to_vec())
}

fn write(lines: &mut Vec<String>, step: Step, read: u8, kept: &mut Option<u8>) -> io::Result<()> {
    match step {
        Step::Write { register, value } => {
            lines.push(format!("write 40 {register:02x} {value:02x}"));
        }
        Step::Update {
            register,
            mask,
            value,
        } => {
            lines.push(format!("write-read 40 {register:02x} then 1 = {read:02x}"));
            lines.push(format!(
                "write 40 {register:02x} {:02x}",
                updated(read, mask, value)
            ));
        }
        Step::Keep { register } => {
            lines.push(format!("write-read 40 {register:02x} then 1 = {read:02x}"));
            *kept = Some(read);
        }
        Step::Restore { register } => {
            let value = kept.ok_or_else(|| io::Error::other("a restore before any keep"))?;
            lines.push(format!("write 40 {register:02x} {value:02x}"));
        }
    }
    Ok(())
}

#[test]
fn each_sequence_equals_the_publisher_trace_over_clear_and_over_set_registers() -> io::Result<()> {
    for (state, read) in STATES {
        let mut kept = None;
        for (name, steps) in SEQUENCES {
            let mut expected = Vec::new();
            for &step in steps {
                write(&mut expected, step, read, &mut kept)?;
            }
            expected.push("result ok".to_owned());
            let recorded = section(&format!("{name} over {state} registers"))?;
            assert_eq!(recorded, expected, "{name} {state}");
        }
    }
    Ok(())
}

#[test]
fn an_update_changes_the_bits_inside_its_mask_alone() {
    assert_eq!(updated(0b1010_1010, 0b0000_1111, 0b0000_0101), 0b1010_0101);
    assert_eq!(updated(0xFF, 0x0B, 0x00), 0xF4);
    assert_eq!(updated(0x00, 0x10, 0x10), 0x10);
    assert_eq!(updated(0x00, 0x0F, 0xFA), 0x0A);
    assert_eq!(updated(0x5A, 0x00, 0xFF), 0x5A);
    assert_eq!(updated(0x5A, 0xFF, 0xC3), 0xC3);
}

#[test]
fn every_update_states_its_value_inside_its_mask() {
    for (name, steps) in SEQUENCES {
        for step in steps {
            if let Step::Update { mask, value, .. } = *step {
                assert_eq!(value & !mask, 0, "{name} {step:?}");
            }
        }
    }
}

#[test]
fn the_open_sequence_keeps_the_clock_gates_and_the_start_sequence_restores_them_first() {
    let keeps: Vec<(&str, u8)> = SEQUENCES
        .iter()
        .flat_map(|&(name, steps)| {
            steps.iter().filter_map(move |step| match *step {
                Step::Keep { register } => Some((name, register)),
                Step::Write { .. } | Step::Update { .. } | Step::Restore { .. } => None,
            })
        })
        .collect();
    let restores: Vec<(&str, u8)> = SEQUENCES
        .iter()
        .flat_map(|&(name, steps)| {
            steps.iter().filter_map(move |step| match *step {
                Step::Restore { register } => Some((name, register)),
                Step::Write { .. } | Step::Update { .. } | Step::Keep { .. } => None,
            })
        })
        .collect();
    assert_eq!(keeps, [("open", CLOCK_OFF)]);
    assert_eq!(restores, [("start", CLOCK_OFF)]);
    assert_eq!(
        OPEN.last(),
        Some(&Step::Keep {
            register: CLOCK_OFF
        })
    );
    assert_eq!(
        START.first(),
        Some(&Step::Restore {
            register: CLOCK_OFF
        })
    );
}

#[test]
fn the_input_sounds_at_the_end_of_the_start_and_falls_silent_at_the_start_of_the_stop() {
    let sound = SILENCE.map(|register| Step::Update {
        register,
        mask: SILENT,
        value: 0x00,
    });
    let silence = SILENCE.map(|register| Step::Update {
        register,
        mask: SILENT,
        value: SILENT,
    });
    assert_eq!(START.get(START.len().saturating_sub(2)..), Some(&sound[..]));
    assert_eq!(STOP.get(..2), Some(&silence[..]));
}
