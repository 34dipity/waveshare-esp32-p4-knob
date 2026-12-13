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
