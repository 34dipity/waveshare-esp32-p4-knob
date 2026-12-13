use es8389::{FORMAT, OPEN, START, STOP, Step, updated};
use std::io;
use vendor_trace::{CODEC_SECTIONS, Trace};

const TRACE: &str = include_str!("../../../verification/vendor-trace/traces/es8389.trace");
const PIN_SETUP: &str = "pin 53 output";
const STATES: [(&str, u8); 2] = [("clear", 0x00), ("set", 0xFF)];
const SEQUENCES: [(&str, &[Step]); 4] = [
    ("open", &OPEN),
    ("format", &FORMAT),
    ("start", &START),
    ("stop", &STOP),
];

fn section(name: &str) -> io::Result<Vec<&'static str>> {
    let trace = Trace::parse(TRACE).map_err(io::Error::other)?;
    trace.require(&CODEC_SECTIONS).map_err(io::Error::other)?;
    Ok(trace.section(name).map_err(io::Error::other)?.to_vec())
}

fn write(lines: &mut Vec<String>, step: Step, read: u8) {
    match step {
        Step::Write { register, value } => {
            lines.push(format!("write 10 {register:02x} {value:02x}"));
        }
        Step::Update {
            register,
            mask,
            value,
        } => {
            lines.push(format!("write-read 10 {register:02x} then 1 = {read:02x}"));
            lines.push(format!(
                "write 10 {register:02x} {:02x}",
                updated(read, mask, value)
            ));
        }
        Step::Amplifier { on: true } => lines.push("pin 53 high".to_owned()),
        Step::Amplifier { on: false } => lines.push("pin 53 low".to_owned()),
    }
}

fn expected(setup: &[&str], steps: &[Step], read: u8) -> Vec<String> {
    let mut expected: Vec<String> = setup.iter().map(|&line| line.to_owned()).collect();
    for &step in steps {
        write(&mut expected, step, read);
    }
    expected.push("result ok".to_owned());
    expected
}

#[test]
fn each_sequence_equals_the_publisher_trace_over_clear_and_over_set_registers() -> io::Result<()> {
    for (name, steps) in SEQUENCES {
        let setup: &[&str] = if name == "open" { &[PIN_SETUP] } else { &[] };
        for (state, read) in STATES {
            let recorded = section(&format!("{name} over {state} registers"))?;
            assert_eq!(recorded, expected(setup, steps, read), "{name} {state}");
        }
    }
    Ok(())
}

#[test]
fn an_update_changes_the_bits_inside_its_mask_alone() {
    assert_eq!(updated(0b1010_1010, 0b0000_1111, 0b0000_0101), 0b1010_0101);
    assert_eq!(updated(0xFF, 0x03, 0x00), 0xFC);
    assert_eq!(updated(0x00, 0x03, 0x03), 0x03);
    assert_eq!(updated(0x00, 0x03, 0xFF), 0x03);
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
fn the_amplifier_stays_off_until_the_output_path_runs() {
    assert_eq!(OPEN.first(), Some(&Step::Amplifier { on: false }));
    let switches = |steps: &[Step]| -> Vec<bool> {
        steps
            .iter()
            .filter_map(|step| match *step {
                Step::Amplifier { on } => Some(on),
                Step::Write { .. } | Step::Update { .. } => None,
            })
            .collect()
    };
    assert_eq!(switches(&OPEN), [false]);
    assert_eq!(switches(&FORMAT), [false; 0]);
    assert_eq!(switches(&START), [true]);
    assert_eq!(switches(&STOP), [false]);
}

#[test]
fn the_output_sounds_after_the_amplifier_turns_on_and_falls_silent_before_it_turns_off()
-> io::Result<()> {
    const OUTPUT_FORMAT: u8 = 0x40;
    const SILENT: u8 = 0x03;
    let place = |steps: &[Step], wanted: Step| {
        steps
            .iter()
            .position(|&step| step == wanted)
            .ok_or_else(|| io::Error::other(format!("no step {wanted:?}")))
    };
    let sound = Step::Update {
        register: OUTPUT_FORMAT,
        mask: SILENT,
        value: 0x00,
    };
    let silence = Step::Update {
        register: OUTPUT_FORMAT,
        mask: SILENT,
        value: SILENT,
    };
    assert_eq!(START.last(), Some(&sound));
    assert!(place(&START, Step::Amplifier { on: true })? < place(&START, sound)?);
    assert_eq!(STOP.first(), Some(&silence));
    assert!(place(&STOP, silence)? < place(&STOP, Step::Amplifier { on: false })?);
    Ok(())
}
