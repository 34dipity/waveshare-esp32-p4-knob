use p4knob_bsp::{sdio::Fault, sip};

fn image(segments: &[(u32, &[u8])]) -> Vec<u8> {
    let mut bytes = vec![0; 24];
    bytes[0] = 0xe9;
    bytes[1] = segments.len() as u8;
    bytes[4..8].copy_from_slice(&0x4030_4000u32.to_le_bytes());
    for &(address, segment) in segments {
        bytes.extend(address.to_le_bytes());
        bytes.extend((segment.len() as u32).to_le_bytes());
        bytes.extend(segment);
    }
    bytes
}

#[test]
fn split_aligned_and_partial_blocks_have_one_sequence() -> Result<(), Fault> {
    let mut writes = Vec::new();
    let firmware = image(&[(0x2000, &[7; 237]), (0x3000, &[4; 4])]);
    let entry = sip::download(&firmware, |bytes| {
        writes.push(bytes.to_vec());
        Ok(())
    })?;
    assert_eq!(entry, 0x4030_4000);
    assert_eq!(writes.len(), 3);
    assert_eq!(
        &writes[0][..20],
        &[
            0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 32, 0, 0, 236, 0, 0, 0
        ]
    );
    assert_eq!(&writes[0][20..], &[7; 236]);
    assert_eq!(
        writes[1],
        [
            0, 0, 24, 0, 1, 0, 0, 0, 1, 0, 0, 0, 236, 32, 0, 0, 4, 0, 0, 0, 7, 0, 0, 0
        ]
    );
    assert_eq!(
        writes[2],
        [
            0, 0, 24, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 48, 0, 0, 4, 0, 0, 0, 4, 4, 4, 4
        ]
    );
    Ok(())
}

#[test]
fn reject_the_entire_image_before_the_first_write() {
    let mut writes = 0;
    let mut reject = |bytes: &[u8]| {
        assert_eq!(
            sip::download(bytes, |_| {
                writes += 1;
                Ok(())
            }),
            Err(Fault::Size)
        );
    };
    let mut firmware = image(&[(4096, &[5; 400]), (128, &[1; 20])]);
    for cut in 0..firmware.len() {
        reject(&firmware[..cut]);
    }
    firmware[0] = 0x99;
    reject(&firmware);
    reject(&image(&[]));
    reject(&image(&[(u32::MAX - 2, &[0])]));
    assert_eq!(writes, 0);
}

#[test]
fn a_transfer_failure_stops_the_download() {
    let mut calls = 0;
    let result = sip::download(&image(&[(0x1000, &[0; 709])]), |_| {
        calls += 1;
        if calls == 2 {
            Err(Fault::Bus(10))
        } else {
            Ok(())
        }
    });
    assert_eq!(result, Err(Fault::Bus(10)));
    assert_eq!(calls, 2);
}

use sip::{Event, Session};

fn packet(kind: u8, code: u8, seq: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = [kind, code].to_vec();
    bytes.extend(((12 + data.len()) as u16).to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend(seq.to_le_bytes());
    bytes.extend(data);
    bytes
}

const START: [u8; 16] = [0, 2, 10, 11, 12, 13, 14, 15, 0, 1, 2, 3, 4, 5, 6, 7];

fn started() -> Result<Session, Fault> {
    let mut sip = Session::default();
    assert_eq!(sip.receive(&mut packet(0, 0, 0, &[]))?.0, Event::Initialize);
    assert_eq!(
        sip.receive(&mut packet(0, 1, 1, &START))?.0,
        Event::Ready([10, 11, 12, 13, 14, 15])
    );
    Ok(sip)
}

#[test]
fn the_boot_handshake_resets_both_sequences_and_sends_the_phy_calibration() -> Result<(), Fault> {
    assert_eq!(
        sip::boot(0x4300_8020),
        [
            0, 4, 20, 0, 5, 0, 0, 0, 0, 0, 0, 0, 32, 128, 0, 67, 1, 0, 0, 0
        ]
    );
    let calibration = core::array::from_fn(|i| i as u8);
    let init = sip::initialize(&calibration);
    assert_eq!(&init[..13], &[0, 4, 156, 0, 7, 0, 0, 0, 0, 0, 0, 0, 3]);
    assert_eq!(&init[13..141], &calibration[8..136]);
    assert_eq!(&init[141..], &[0; 15]);
    let mut sip = Session::default();
    assert!(sip.receive(&mut packet(0, 1, 0, &START)).is_err());
    assert!(sip.receive(&mut packet(1, 0, 0, &[])).is_err());
    assert_eq!(sip.receive(&mut packet(0, 0, 0, &[]))?.0, Event::Initialize);
    let mut empty = START;
    empty[1] = 0;
    for mut bad in [
        packet(0, 0, 1, &[]),
        packet(0, 1, 1, &empty),
        packet(0, 1, 1, &START[..12]),
    ] {
        assert!(sip.receive(&mut bad).is_err());
    }
    assert_eq!(
        sip.receive(&mut packet(0, 1, 1, &START))?.0,
        Event::Ready([10, 11, 12, 13, 14, 15])
    );
    Ok(())
}

#[test]
fn a_chain_preserves_each_frame_and_the_coexistence_state() -> Result<(), Fault> {
    let mut session = started()?;
    let first = packet(0x11, 1, 2, &[8; 16]);
    let second = packet(2, 0, 3, &[1; 12]);
    let mut bytes = [
        first.clone(),
        second.clone(),
        packet(0, 24, 4, &[1, 0, 0, 2, 3, 0, 0, 0]),
        packet(0, 99, 5, &[]),
    ]
    .concat();
    let (event, rest) = session.receive(&mut bytes)?;
    assert_eq!(event, Event::Wifi(&mut first.clone()));
    let (event, rest) = session.receive(rest)?;
    assert_eq!(event, Event::Wifi(&mut second.clone()));
    let (event, rest) = session.receive(rest)?;
    assert_eq!(event, Event::Coexist([1, 512, 3]));
    assert_eq!(session.receive(rest)?, (Event::Other, &mut [][..]));
    Ok(())
}

#[test]
fn a_short_frame_or_duplicate_cannot_advance_the_sequence() -> Result<(), Fault> {
    let mut session = started()?;
    for mut bad in [
        vec![],
        vec![1; 8],
        packet(0, 24, 2, &[1; 4]),
        packet(0, 0, 2, &[]),
        packet(2, 0, 2, &[1; 2]),
        packet(1, 1, 1, &[]),
        packet(3, 0, 2, &[]),
    ] {
        assert!(session.receive(&mut bad).is_err());
    }
    for len in [0, 4, 8, 13, 20, 65535u16] {
        let mut bad = packet(1, 0, 2, &[3; 4]);
        bad[2..4].copy_from_slice(&len.to_le_bytes());
        assert!(session.receive(&mut bad).is_err());
    }
    let mut valid = packet(2, 1, 2, &[1; 8]);
    assert!(session.receive(&mut valid)?.1.is_empty());
    assert!(session.receive(&mut valid).is_err());
    Ok(())
}

use sip::Wifi;

#[test]
fn station_data_and_commands_share_the_sequence_after_calibration() -> Result<(), Fault> {
    let mut session = started()?;
    let mut buffer = [0xff; 2048];
    let payload = Wifi::Command {
        code: 11,
        data: &[6; 13],
    };
    for _ in 0..2 {
        assert_eq!(session.encode(payload, &mut buffer)?, 512);
        assert_eq!(&buffer[..12], &[0, 4, 25, 0, 11, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(&buffer[12..25], &[6; 13]);
        assert_eq!(&buffer[25..512], &[0; 487]);
        assert_eq!(buffer[512], 255);
    }
    session.sent();
    for (ampdu, kind, seq) in [(true, 2, 2), (false, 1, 3)] {
        let packet = Wifi::Data {
            ampdu,
            tid: 7,
            ac: 1,
            crypto: 3,
            key: 9,
            data: &[5; 501],
        };
        assert_eq!(session.encode(packet, &mut buffer)?, 1024);
        assert_eq!(&buffer[..12], &[kind, 4, 1, 2, 7, 1, 6, 9, seq, 0, 0, 0]);
        assert_eq!(&buffer[12..513], &[5; 501]);
        assert_eq!(&buffer[513..1024], &[0; 511]);
        session.sent();
    }
    Ok(())
}

#[test]
fn packet_size_and_readiness_are_checked_before_writing_to_the_bus() -> Result<(), Fault> {
    let mut buffer = [0xff; 2048];
    let command = |data| Wifi::Command { code: 29, data };
    assert_eq!(
        Session::default().encode(command(&[]), &mut buffer),
        Err(Fault::Size)
    );
    let session = started()?;
    assert_eq!(
        session.encode(command(&[0; 2037]), &mut buffer),
        Err(Fault::Size)
    );
    assert_eq!(
        session.encode(command(&[0; 5]), &mut buffer[..511]),
        Err(Fault::Size)
    );
    assert_eq!(buffer, [0xff; 2048]);
    assert_eq!(session.encode(command(&[0; 2036]), &mut buffer)?, 2048);
    Ok(())
}

use sip::Hci;

#[test]
fn bluetooth_consumes_one_credit_and_strips_the_sbp_header() -> Result<(), Fault> {
    let mut hci = Hci::default();
    let mut buffer = [0xff; 1040];
    assert_eq!(hci.encode(&[4, 5, 6], &mut buffer)?, Some(11));
    assert_eq!(&buffer[..11], &[11, 0, 0, 0, 0, 0, 0, 0, 4, 5, 6]);
    assert_eq!(Hci::receive(&mut buffer[..11])?, [4, 5, 6]);
    assert_eq!(hci.encode(&[1], &mut buffer)?, None);
    hci.grant();
    hci.grant();
    assert_eq!(hci.encode(&[7], &mut buffer)?, Some(9));
    assert_eq!(&buffer[..9], &[9, 0, 0, 0, 1, 0, 0, 0, 7]);
    assert_eq!(hci.encode(&[2], &mut buffer)?, None);
    Ok(())
}

#[test]
fn invalid_hci_lengths_leave_the_credit_available() -> Result<(), Fault> {
    let mut hci = Hci::default();
    let mut buffer = [0xff; 1040];
    for len in [0, 1027, 1034] {
        assert_eq!(hci.encode(&vec![1; len], &mut buffer), Err(Fault::Size));
    }
    assert_eq!(hci.encode(&[1], &mut buffer[..8]), Err(Fault::Size));
    assert_eq!(hci.encode(&[4; 1026], &mut buffer)?, Some(1034));
    for len in [0, 1, 7, 8, 1033, 1035] {
        assert_eq!(Hci::receive(&mut buffer[..len]), Err(Fault::Size));
    }
    assert_eq!(Hci::receive(&mut buffer[..1034])?, [4; 1026]);
    buffer[3] = 1;
    assert_eq!(Hci::receive(&mut buffer[..1034]), Err(Fault::Size));
    Ok(())
}

#[test]
fn calibration_requires_a_power_of_two_between_four_and_2048_bytes() -> Result<(), Fault> {
    for block in [0u16, 1, 2, 4, 8, 12, 256, 512, 1024, 1536, 2048, 4096] {
        let mut session = Session::default();
        session.receive(&mut packet(0, 0, 0, &[]))?;
        let mut payload = START;
        payload[..2].copy_from_slice(&block.to_le_bytes());
        if matches!(block, 4 | 8 | 256 | 512 | 1024 | 2048) {
            assert_eq!(
                session.receive(&mut packet(0, 1, 1, &payload))?.0,
                Event::Ready([10, 11, 12, 13, 14, 15])
            );
        } else {
            assert_eq!(
                session.receive(&mut packet(0, 1, 1, &payload)),
                Err(Fault::Size)
            );
            assert_eq!(
                session.receive(&mut packet(0, 1, 1, &START))?.0,
                Event::Ready([10, 11, 12, 13, 14, 15])
            );
        }
    }
    Ok(())
}

#[test]
fn a_bluetooth_frame_fits_its_exact_word_capacity() -> Result<(), Fault> {
    for len in [1, 3, 4, 5, 1024, 1026usize] {
        let mut hci = Hci::default();
        let size = (len + 8).next_multiple_of(4);
        let mut buffer = vec![0; size];
        let data = vec![9; len];
        assert_eq!(hci.encode(&data, &mut buffer[..size - 1]), Err(Fault::Size));
        assert_eq!(hci.encode(&data, &mut buffer)?, Some(len + 8));
        assert_eq!(Hci::receive(&mut buffer[..len + 8])?, data);
    }
    Ok(())
}
