use host_link::{
    FRAME_CAPACITY,
    cobs::CobsFault,
    crc::crc32,
    frame::{Decoder, Feed, FrameFault, encode},
};

fn framed(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0; FRAME_CAPACITY];
    let length = encode(payload, &mut out).unwrap_or_default();
    out.truncate(length);
    out
}

#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Frame(Vec<u8>),
    Fault(FrameFault),
}

fn fed(buffer: &mut [u8], stream: &[u8]) -> Vec<Seen> {
    let mut decoder = Decoder::new(buffer);
    let mut seen = Vec::new();
    for &byte in stream {
        match decoder.feed(byte) {
            Feed::Pending => {}
            Feed::Frame(payload) => seen.push(Seen::Frame(payload.to_vec())),
            Feed::Fault(fault) => seen.push(Seen::Fault(fault)),
        }
    }
    seen
}

fn kept(decoder: &mut Decoder<'_>, stream: &[u8]) -> Vec<Seen> {
    let mut seen = Vec::new();
    for &byte in stream {
        match decoder.feed(byte) {
            Feed::Pending => {}
            Feed::Frame(payload) => seen.push(Seen::Frame(payload.to_vec())),
            Feed::Fault(fault) => seen.push(Seen::Fault(fault)),
        }
    }
    seen
}

#[test]
fn a_reset_drops_a_partial_frame_and_the_rest_of_an_overlong_one() {
    let frame = framed(&[0x01, 0x05, 0x02]);
    let mut buffer = [0; FRAME_CAPACITY];
    let mut decoder = Decoder::new(&mut buffer);
    assert_eq!(kept(&mut decoder, frame.get(..3).unwrap_or_default()), []);
    decoder.reset();
    assert_eq!(
        kept(&mut decoder, &frame),
        [Seen::Frame(Vec::from([0x01, 0x05, 0x02]))],
        "a partial frame"
    );

    let mut small = [0; 8];
    let mut decoder = Decoder::new(&mut small);
    assert_eq!(
        kept(&mut decoder, &[0x11; 12]),
        [Seen::Fault(FrameFault::Overlong)]
    );
    decoder.reset();
    assert_eq!(
        kept(&mut decoder, &framed(&[0x01])),
        [Seen::Frame(Vec::from([0x01]))],
        "an overlong frame"
    );
}

#[test]
fn the_checksum_matches_the_published_check_value() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn a_frame_ends_with_its_only_zero_and_decodes_byte_by_byte() {
    let payload = [0x01, 0x00, 0x02, 0x00, 0x00, 0xFF];
    let frame = framed(&payload);
    assert_eq!(frame.last(), Some(&0));
    assert_eq!(frame.iter().filter(|&&byte| byte == 0).count(), 1);
    let mut buffer = [0; FRAME_CAPACITY];
    assert_eq!(fed(&mut buffer, &frame), [Seen::Frame(payload.to_vec())]);
}

#[test]
fn back_to_back_frames_and_leading_zeros_decode_in_order() {
    let stream = [
        Vec::from([0, 0]),
        framed(&[0x01, 0x05]),
        framed(&[0x01, 0x06, 0x02]),
    ]
    .concat();
    let mut buffer = [0; FRAME_CAPACITY];
    assert_eq!(
        fed(&mut buffer, &stream),
        [
            Seen::Frame(Vec::from([0x01, 0x05])),
            Seen::Frame(Vec::from([0x01, 0x06, 0x02]))
        ]
    );
}

#[test]
fn a_changed_byte_fails_the_checksum_and_the_next_frame_still_decodes() {
    let mut damaged = framed(&[0x01, 0x05, 0x02]);
    if let Some(byte) = damaged.get_mut(2) {
        *byte ^= 0x40;
    }
    let stream = [damaged, framed(&[0x01, 0x02, 0x03])].concat();
    let mut buffer = [0; FRAME_CAPACITY];
    assert_eq!(
        fed(&mut buffer, &stream),
        [
            Seen::Fault(FrameFault::Checksum),
            Seen::Frame(Vec::from([0x01, 0x02, 0x03]))
        ]
    );
}

#[test]
fn a_frame_longer_than_the_buffer_faults_once_and_the_decoder_waits_for_its_end() {
    let mut buffer = [0; 8];
    let stream = [vec![0x11; 20], Vec::from([0]), framed(&[0x01])].concat();
    assert_eq!(
        fed(&mut buffer, &stream),
        [
            Seen::Fault(FrameFault::Overlong),
            Seen::Frame(Vec::from([0x01]))
        ]
    );
}

#[test]
fn a_frame_without_room_for_a_checksum_or_with_a_broken_block_faults() {
    let mut buffer = [0; FRAME_CAPACITY];
    assert_eq!(
        fed(&mut buffer, &[0x03, 0x11, 0x22, 0x00]),
        [Seen::Fault(FrameFault::Short)]
    );
    assert_eq!(
        fed(&mut buffer, &[0x09, 0x11, 0x22, 0x00]),
        [Seen::Fault(FrameFault::Cobs(CobsFault::Truncated))]
    );
}

#[test]
fn a_payload_that_fills_the_capacity_frames_and_decodes() {
    let payload: Vec<u8> = (0..host_link::message::PAYLOAD_CAPACITY)
        .map(|index| u8::try_from(index % 251).unwrap_or_default())
        .collect();
    let frame = framed(&payload);
    assert!(frame.len() <= FRAME_CAPACITY);
    let mut buffer = [0; FRAME_CAPACITY];
    assert_eq!(fed(&mut buffer, &frame), [Seen::Frame(payload)]);
    let mut short = vec![0; frame.len() - 1];
    assert_eq!(encode(&[0x01; 8], &mut short[..4]), Err(host_link::Room));
}

#[test]
fn the_frame_reserves_a_delimiter_and_rejects_a_checksum_without_a_payload() {
    use host_link::frame::capacity;
    for (payload, room) in [(0, 6), (1, 7), (249, 255), (250, 257), (2051, 2065)] {
        assert_eq!(capacity(payload), room);
    }
    let mut stream = framed(&[]);
    stream.extend(framed(b"new"));
    assert_eq!(
        fed(&mut [0; 16], &stream),
        [Seen::Fault(FrameFault::Short), Seen::Frame(b"new".to_vec())]
    );
}
