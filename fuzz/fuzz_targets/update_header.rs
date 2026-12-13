#![no_main]

use device_core::update::{
    CHIP_AT, DESCRIPTOR_BYTES, DESCRIPTOR_MAGIC, ESP32P4, HEADER_BYTES, IMAGE_MAGIC, PREFIX_BYTES,
    Revision, SEGMENT_COUNT_AT, SEGMENT_HEADER_BYTES, SEGMENT_LENGTH_AT, check,
};
use libfuzzer_sys::fuzz_target;

const CHIPS: [u16; 4] = [0, 300, 301, u16::MAX];

fn verdict(image: &[u8]) {
    for chip in CHIPS.map(Revision::new) {
        if let Ok(app) = check(image, chip) {
            for text in [app.version(), app.project_name(), app.framework()] {
                assert!(text.bytes().all(|byte| (0x20..=0x7E).contains(&byte)));
            }
            assert_eq!(check(&image[..PREFIX_BYTES], chip), Ok(app));
        }
    }
}

fn sealed(body: &[u8]) -> Vec<u8> {
    let mut image = vec![0; HEADER_BYTES + SEGMENT_HEADER_BYTES];
    image[0] = IMAGE_MAGIC;
    image[SEGMENT_COUNT_AT] = 1;
    image[CHIP_AT..CHIP_AT + 2].copy_from_slice(&ESP32P4.to_le_bytes());
    let length = u32::try_from(DESCRIPTOR_BYTES).unwrap_or(u32::MAX);
    let at = HEADER_BYTES + SEGMENT_LENGTH_AT;
    image[at..at + 4].copy_from_slice(&length.to_le_bytes());
    image.extend(DESCRIPTOR_MAGIC.to_le_bytes());
    image.extend(body);
    if image.len() < PREFIX_BYTES {
        image.resize(PREFIX_BYTES, 0);
    }
    image
}

fuzz_target!(|bytes: &[u8]| {
    verdict(bytes);
    verdict(&sealed(bytes));
});
