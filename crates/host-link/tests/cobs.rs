use host_link::{
    Room,
    cobs::{CobsFault, decode_in_place, encode, encoded_capacity},
};

fn encoded(input: &[u8]) -> Result<Vec<u8>, Room> {
    let mut out = vec![0; encoded_capacity(input.len())];
    let length = encode(input, &mut out)?;
    out.truncate(length);
    Ok(out)
}

fn decoded(input: &[u8]) -> Result<Vec<u8>, CobsFault> {
    let mut buffer = input.to_vec();
    let length = decode_in_place(&mut buffer)?;
    buffer.truncate(length);
    Ok(buffer)
}

fn run(range: core::ops::RangeInclusive<u8>) -> Vec<u8> {
    range.collect()
}

#[test]
fn the_published_examples_encode_to_their_published_bytes() {
    let cases: Vec<(Vec<u8>, Vec<u8>)> = Vec::from([
        (Vec::from([0x00]), Vec::from([0x01, 0x01])),
        (Vec::from([0x00, 0x00]), Vec::from([0x01, 0x01, 0x01])),
        (
            Vec::from([0x00, 0x11, 0x00]),
            Vec::from([0x01, 0x02, 0x11, 0x01]),
        ),
        (
            Vec::from([0x11, 0x22, 0x00, 0x33]),
            Vec::from([0x03, 0x11, 0x22, 0x02, 0x33]),
        ),
        (
            Vec::from([0x11, 0x22, 0x33, 0x44]),
            Vec::from([0x05, 0x11, 0x22, 0x33, 0x44]),
        ),
        (
            Vec::from([0x11, 0x00, 0x00, 0x00]),
            Vec::from([0x02, 0x11, 0x01, 0x01, 0x01]),
        ),
        (
            run(0x01..=0xFE),
            [Vec::from([0xFF]), run(0x01..=0xFE)].concat(),
        ),
        (
            [Vec::from([0x00]), run(0x01..=0xFE)].concat(),
            [Vec::from([0x01, 0xFF]), run(0x01..=0xFE)].concat(),
        ),
        (
            run(0x01..=0xFF),
            [Vec::from([0xFF]), run(0x01..=0xFE), Vec::from([0x02, 0xFF])].concat(),
        ),
        (
            [run(0x02..=0xFF), Vec::from([0x00])].concat(),
            [Vec::from([0xFF]), run(0x02..=0xFF), Vec::from([0x01, 0x01])].concat(),
        ),
        (
            [run(0x03..=0xFF), Vec::from([0x00, 0x01])].concat(),
            [Vec::from([0xFE]), run(0x03..=0xFF), Vec::from([0x02, 0x01])].concat(),
        ),
    ]);
    for (input, output) in cases {
        assert_eq!(encoded(&input), Ok(output.clone()), "{input:02x?}");
        assert_eq!(decoded(&output), Ok(input.clone()), "{output:02x?}");
    }
    assert_eq!(encoded(&[]), Ok(Vec::from([0x01])));
    assert_eq!(decoded(&[0x01]), Ok(Vec::new()));
}

#[test]
fn every_encoding_holds_no_zero_and_decodes_to_its_input() {
    let mut state: u32 = 0x2545_F491;
    for length in (0..600).step_by(7).chain([253, 254, 255, 508, 509, 510]) {
        let input: Vec<u8> = (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                if state.is_multiple_of(4) {
                    0
                } else {
                    state.to_le_bytes()[1]
                }
            })
            .collect();
        let output = encoded(&input);
        assert!(
            output.is_ok(),
            "the encoding of {length} bytes found no room"
        );
        let output = output.unwrap_or_default();
        assert!(output.len() <= encoded_capacity(length), "{length}");
        assert!(!output.contains(&0), "{length}");
        assert_eq!(decoded(&output), Ok(input), "{length}");
    }
}

#[test]
fn an_output_without_room_refuses_the_encoding() {
    let mut out = [0; 4];
    assert_eq!(encode(&[0x11, 0x22, 0x33, 0x44], &mut out), Err(Room));
    let mut empty: [u8; 0] = [];
    assert_eq!(encode(&[], &mut empty), Err(Room));
}

#[test]
fn a_zero_or_a_block_past_the_end_refuses_the_decoding() {
    assert_eq!(decoded(&[0x00]), Err(CobsFault::Zero));
    assert_eq!(decoded(&[0x03, 0x11, 0x00]), Err(CobsFault::Zero));
    assert_eq!(decoded(&[0x05, 0x11, 0x22]), Err(CobsFault::Truncated));
    assert_eq!(
        decoded(&[0x02, 0x11, 0x04, 0x22]),
        Err(CobsFault::Truncated)
    );
}
