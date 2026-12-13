use device_core::update::{self, Field, Revision};
use xtask::image::{
    BOOTLOADER_OFFSET, Expectation, FLASH_BYTES, ImageFault, Part, check, check_update, source,
    source_mark,
};

const TABLE: usize = 0x8000;
const APP: usize = 0x11_0000;
const ESP32P4: u16 = 0x0012;
const ESP32S3: u16 = 0x0009;
const EMULATED_FLASH_BYTES: usize = 16 * 1024 * 1024;
const SOURCE: &str = "0123456789ab";
const EXPECTATION: Expectation<'static> = Expectation {
    flash_bytes: FLASH_BYTES,
    partition_table_offset: TABLE,
    lowest_revision: 300,
    framework: "v5.5.6",
    source: Some(SOURCE),
};

fn app_with(mark: &[u8]) -> Vec<u8> {
    let mut data = vec![0x5A_u8; 40];
    data.extend_from_slice(mark);
    data.extend_from_slice(b"knob started boot_key_high=");
    firmware_image(ESP32P4, 300, &[descriptor("v5.5.6"), data])
}

fn firmware_image(chip: u16, revision: u16, segments: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![0_u8; 24];
    bytes[0] = 0xE9;
    bytes[1] = u8::try_from(segments.len()).unwrap_or(u8::MAX);
    bytes[12..14].copy_from_slice(&chip.to_le_bytes());
    bytes[15..17].copy_from_slice(&revision.to_le_bytes());
    for segment in segments {
        bytes.extend_from_slice(&0x4000_0000_u32.to_le_bytes());
        bytes.extend_from_slice(
            &u32::try_from(segment.len())
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        );
        bytes.extend_from_slice(segment);
    }
    bytes
}

fn descriptor(framework: &str) -> Vec<u8> {
    let mut bytes = vec![0_u8; 256];
    bytes[..4].copy_from_slice(&0xABCD_5432_u32.to_le_bytes());
    bytes[112..112 + framework.len()].copy_from_slice(framework.as_bytes());
    bytes
}

fn partition(kind: u8, offset: usize) -> [u8; 32] {
    let mut entry = [0_u8; 32];
    entry[0] = 0xAA;
    entry[1] = 0x50;
    entry[2] = kind;
    entry[4..8].copy_from_slice(&u32::try_from(offset).unwrap_or(u32::MAX).to_le_bytes());
    entry
}

struct Layout {
    bytes: usize,
    bootloader: Vec<u8>,
    table: Vec<[u8; 32]>,
    app: Vec<u8>,
}

impl Layout {
    fn valid() -> Self {
        Self {
            bytes: FLASH_BYTES,
            bootloader: firmware_image(ESP32P4, 300, &[vec![0; 64]]),
            table: Vec::from([partition(1, 0x9000), partition(0, APP)]),
            app: app_with(source_mark(SOURCE).as_bytes()),
        }
    }

    fn build(&self) -> Vec<u8> {
        let mut image = vec![0xFF_u8; self.bytes];
        place(&mut image, BOOTLOADER_OFFSET, &self.bootloader);
        for (index, entry) in self.table.iter().enumerate() {
            place(&mut image, TABLE + index * 32, entry);
        }
        place(&mut image, APP, &self.app);
        image
    }
}

fn place(image: &mut [u8], offset: usize, bytes: &[u8]) {
    if let Some(target) = image.get_mut(offset..offset + bytes.len()) {
        target.copy_from_slice(bytes);
    }
}

#[test]
fn a_consistent_image_is_accepted() {
    assert_eq!(check(&Layout::valid().build(), &EXPECTATION), Ok(()));
}

#[test]
fn the_app_names_the_source_of_the_build() {
    let mut layout = Layout::valid();
    assert_eq!(source(&layout.build()), Some(SOURCE.to_owned()));
    for stale in ["fedcba987654", "0123456789ab-dirty", "unknown"] {
        layout.app = app_with(source_mark(stale).as_bytes());
        assert_eq!(
            check(&layout.build(), &EXPECTATION),
            Err(ImageFault::Source {
                actual: stale.to_owned()
            }),
            "{stale}"
        );
        let any = Expectation {
            source: None,
            ..EXPECTATION
        };
        assert_eq!(check(&layout.build(), &any), Ok(()), "{stale}");
    }
}

#[test]
fn an_app_without_a_whole_mark_of_its_source_is_rejected() {
    let unended = [b"knob-source=".as_slice(), &[b'a'; 80]].concat();
    for mark in [
        b"".as_slice(),
        b"knob-source=;",
        &unended,
        b"knob-source=0123 56;",
    ] {
        let layout = Layout {
            app: app_with(mark),
            ..Layout::valid()
        };
        assert_eq!(
            check(&layout.build(), &EXPECTATION),
            Err(ImageFault::NoSource),
            "{}",
            String::from_utf8_lossy(mark)
        );
    }
}

#[test]
fn two_marks_of_different_sources_are_rejected() {
    let both = [
        source_mark(SOURCE).into_bytes(),
        vec![0; 8],
        source_mark("fedcba987654").into_bytes(),
    ]
    .concat();
    let layout = Layout {
        app: app_with(&both),
        ..Layout::valid()
    };
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::Source {
            actual: "fedcba987654".to_owned()
        })
    );
}

#[test]
fn the_image_fills_the_flash_exactly() {
    for bytes in [FLASH_BYTES - 1, FLASH_BYTES + 1, EMULATED_FLASH_BYTES] {
        let layout = Layout {
            bytes,
            ..Layout::valid()
        };
        assert_eq!(
            check(&layout.build(), &EXPECTATION),
            Err(ImageFault::Size {
                actual: bytes,
                expected: FLASH_BYTES
            })
        );
    }
}

#[test]
fn the_expected_flash_size_follows_the_target() {
    let emulated = Expectation {
        flash_bytes: EMULATED_FLASH_BYTES,
        ..EXPECTATION
    };
    let layout = Layout {
        bytes: EMULATED_FLASH_BYTES,
        ..Layout::valid()
    };
    assert_eq!(check(&layout.build(), &emulated), Ok(()));
    assert_eq!(
        check(&Layout::valid().build(), &emulated),
        Err(ImageFault::Size {
            actual: FLASH_BYTES,
            expected: EMULATED_FLASH_BYTES
        })
    );
}

#[test]
fn the_bootloader_targets_the_chip() {
    let mut layout = Layout::valid();
    layout.bootloader = firmware_image(ESP32S3, 300, &[vec![0; 64]]);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::Chip {
            part: Part::Bootloader,
            actual: ESP32S3
        })
    );
    layout.bootloader[0] = 0x00;
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::Magic {
            part: Part::Bootloader
        })
    );
}

#[test]
fn the_bootloader_ends_before_the_partition_table() {
    let mut layout = Layout::valid();
    layout.bootloader = firmware_image(ESP32P4, 300, &[vec![0; TABLE - BOOTLOADER_OFFSET]]);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::BootloaderOverlapsTable {
            end: BOOTLOADER_OFFSET + 24 + 8 + (TABLE - BOOTLOADER_OFFSET)
        })
    );
}

#[test]
fn the_partition_table_names_an_app() {
    let mut layout = Layout::valid();
    layout.table = Vec::from([partition(1, 0x9000)]);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::NoAppPartition)
    );
    layout.table = Vec::new();
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::NoPartitionTable)
    );
}

#[test]
fn the_app_targets_the_chip_and_the_lowest_revision() {
    let mut layout = Layout::valid();
    layout.app = firmware_image(ESP32S3, 300, &[descriptor("v5.5.6")]);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::Chip {
            part: Part::App,
            actual: ESP32S3
        })
    );
    for revision in [0, 299, 301] {
        layout.app = firmware_image(ESP32P4, revision, &[descriptor("v5.5.6")]);
        assert_eq!(
            check(&layout.build(), &EXPECTATION),
            Err(ImageFault::Revision { actual: revision }),
            "{revision}"
        );
    }
    layout.app = vec![0xFF; 64];
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::Magic { part: Part::App })
    );
}

#[test]
fn the_app_names_the_expected_framework_release() {
    let mut layout = Layout::valid();
    for framework in ["v6.1", "v5.5.6-dirty", "v5.5.5", ""] {
        layout.app = firmware_image(ESP32P4, 300, &[descriptor(framework)]);
        assert_eq!(
            check(&layout.build(), &EXPECTATION),
            Err(ImageFault::Framework {
                actual: framework.to_owned()
            }),
            "{framework}"
        );
    }
    layout.app = firmware_image(ESP32P4, 300, &[vec![0; 256]]);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::NoAppDescriptor)
    );
}

#[test]
fn the_app_holds_1_to_16_segments() {
    let mut layout = Layout::valid();
    for count in [0, 17] {
        layout.app[1] = count;
        assert_eq!(
            check(&layout.build(), &EXPECTATION),
            Err(ImageFault::Update(update::ImageFault::Segments(count))),
            "{count}"
        );
    }
    layout.app[1] = 16;
    assert_eq!(check(&layout.build(), &EXPECTATION), Ok(()));
}

#[test]
fn the_app_accepts_the_lowest_revision_up_to_its_highest() {
    let mut layout = Layout::valid();
    layout.app[17..19].copy_from_slice(&299_u16.to_le_bytes());
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::Update(update::ImageFault::NewChip {
            highest: Revision::new(299),
            chip: Revision::new(300),
        }))
    );
    layout.app[17..19].copy_from_slice(&300_u16.to_le_bytes());
    assert_eq!(check(&layout.build(), &EXPECTATION), Ok(()));
}

#[test]
fn the_app_names_its_version_in_printable_ascii() {
    let mut descriptor = descriptor("v5.5.6");
    descriptor[16..20].copy_from_slice(b"\x1b[2J");
    let mut layout = Layout::valid();
    layout.app = firmware_image(ESP32P4, 300, &[descriptor]);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::Update(update::ImageFault::Character {
            field: Field::Version,
            at: 0,
        }))
    );
}

#[test]
fn an_app_partition_beyond_the_flash_is_rejected() {
    let mut layout = Layout::valid();
    layout.table = Vec::from([partition(0, FLASH_BYTES)]);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::Truncated { part: Part::App })
    );
}

const SLOT: usize = 0x70_0000;

fn sized(mut entry: [u8; 32], size: usize) -> [u8; 32] {
    entry[8..12].copy_from_slice(&u32::try_from(size).unwrap_or(u32::MAX).to_le_bytes());
    entry
}

fn slotted() -> Layout {
    Layout {
        table: Vec::from([
            sized(partition(1, 0x9000), 0x6000),
            sized(partition(0, APP), SLOT),
            sized(partition(0, APP + SLOT), SLOT),
        ]),
        ..Layout::valid()
    }
}

#[test]
fn the_update_image_is_the_app_of_the_merged_image() {
    let layout = slotted();
    let merged = layout.build();
    assert_eq!(check_update(&layout.app, &merged, &EXPECTATION), Ok(()));
    let mut changed = layout.app.clone();
    if let Some(byte) = changed.last_mut() {
        *byte ^= 1;
    }
    assert_eq!(
        check_update(&changed, &merged, &EXPECTATION),
        Err(ImageFault::UpdateDiffers {
            at: layout.app.len() - 1
        })
    );
}

#[test]
fn a_merged_image_fails_the_update_check_of_the_core() {
    let merged = slotted().build();
    assert_eq!(
        check_update(&merged, &merged, &EXPECTATION),
        Err(ImageFault::Magic { part: Part::App }),
        "a merged image starts with the padding before the bootloader"
    );
}

#[test]
fn an_app_slot_past_the_window_of_the_flash_cache_is_rejected() {
    let mut layout = slotted();
    layout.table[2] = sized(partition(0, 0xD1_0000), 0xC0_0000);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Err(ImageFault::SlotPastCacheWindow {
            offset: 0xD1_0000,
            end: 0x191_0000
        })
    );
    layout.table[2] = sized(partition(0, 0x81_0000), 0x70_0000);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Ok(()),
        "a slot that ends at 0xf10000 lies inside the window"
    );
    layout.table[2] = sized(partition(0, 0x81_0000), 0x7F_0000);
    assert_eq!(
        check(&layout.build(), &EXPECTATION),
        Ok(()),
        "a slot that ends at 16 MiB lies inside the window"
    );
}

#[test]
fn the_update_image_fits_each_app_slot() {
    let mut layout = slotted();
    let short = layout.app.len() - 1;
    layout.table[2] = sized(partition(0, APP + SLOT), short);
    assert_eq!(
        check_update(&layout.app, &layout.build(), &EXPECTATION),
        Err(ImageFault::UpdateExceedsSlot {
            length: layout.app.len(),
            slot: short
        })
    );
}
