use std::collections::BTreeSet;

use device_core::update::{
    App, Field, ImageFault, PREFIX_BYTES, Part, Progress, Revision, Revisions, Transfer,
    TransferFault, check, proven,
};

const PREFIX: usize = 24 + 8 + 256;

const BUILT_V5: [u8; PREFIX] = [
    0xe9, 0x08, 0x02, 0x5f, 0x06, 0x0c, 0xf2, 0x4f, 0xee, 0x00, 0x00, 0x00, 0x12, 0x00, 0x00, 0x2c,
    0x01, 0x8f, 0x01, 0x00, 0x00, 0x00, 0x00, 0x01, 0x20, 0x00, 0x0a, 0x40, 0x18, 0x2d, 0x13, 0x00,
    0x32, 0x54, 0xcd, 0xab, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x37, 0x33, 0x66, 0x66, 0x61, 0x39, 0x63, 0x2d, 0x64, 0x69, 0x72, 0x74, 0x79, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x6c, 0x69, 0x62, 0x65, 0x73, 0x70, 0x69, 0x64, 0x66, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x30, 0x31, 0x3a, 0x35, 0x38, 0x3a, 0x31, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x4e, 0x6f, 0x76, 0x20, 0x32, 0x30, 0x20, 0x32, 0x30, 0x32, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x76, 0x35, 0x2e, 0x35, 0x2e, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xad, 0x70, 0x62, 0x3a, 0xeb, 0x89, 0xf0, 0x1d, 0xd9, 0x6f, 0x45, 0x0a, 0xfd, 0xab, 0xa4, 0xe3,
    0xbe, 0xc2, 0x7f, 0xec, 0x73, 0x3e, 0xe2, 0x7b, 0x66, 0xab, 0x41, 0xef, 0x3f, 0x43, 0x02, 0x10,
    0x00, 0x00, 0xc7, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

const BUILT_V6: [u8; PREFIX] = [
    0xe9, 0x08, 0x02, 0x5f, 0xfe, 0x0b, 0xf2, 0x4f, 0xee, 0x00, 0x00, 0x00, 0x12, 0x00, 0x00, 0x2c,
    0x01, 0x8f, 0x01, 0x00, 0x00, 0x00, 0x00, 0x01, 0x20, 0x00, 0x0a, 0x40, 0xbc, 0x4e, 0x13, 0x00,
    0x32, 0x54, 0xcd, 0xab, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x37, 0x33, 0x66, 0x66, 0x61, 0x39, 0x63, 0x2d, 0x64, 0x69, 0x72, 0x74, 0x79, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x6c, 0x69, 0x62, 0x65, 0x73, 0x70, 0x69, 0x64, 0x66, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x30, 0x32, 0x3a, 0x31, 0x33, 0x3a, 0x30, 0x37, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x4e, 0x6f, 0x76, 0x20, 0x32, 0x30, 0x20, 0x32, 0x30, 0x32, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x76, 0x36, 0x2e, 0x31, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xcf, 0x80, 0xce, 0xb0, 0x7e, 0x94, 0x18, 0x63, 0x91, 0xfd, 0xde, 0x16, 0x20, 0xa2, 0xf3, 0x68,
    0xca, 0x6a, 0xa5, 0xce, 0x59, 0xa1, 0xa5, 0x96, 0x14, 0x5a, 0x82, 0x3d, 0xc4, 0xf0, 0x4f, 0x6b,
    0x00, 0x00, 0xc7, 0x00, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

const CHIP: Revision = Revision::new(300);

const MAGIC_AT: usize = 0;
const SEGMENTS_AT: usize = 1;
const CHIP_AT: usize = 12;
const LOWEST_AT: usize = 15;
const HIGHEST_AT: usize = 17;
const LENGTH_AT: usize = 24 + 4;
const DESCRIPTOR_AT: usize = 24 + 8;
const VERSION_AT: usize = DESCRIPTOR_AT + 16;
const PROJECT_NAME_AT: usize = DESCRIPTOR_AT + 48;
const FRAMEWORK_AT: usize = DESCRIPTOR_AT + 112;
const TEXT: usize = 32;
const FIELDS: [(Field, usize); 3] = [
    (Field::Version, VERSION_AT),
    (Field::ProjectName, PROJECT_NAME_AT),
    (Field::Framework, FRAMEWORK_AT),
];
const READ: [(usize, usize); 9] = [
    (MAGIC_AT, 1),
    (SEGMENTS_AT, 1),
    (CHIP_AT, 2),
    (LOWEST_AT, 2),
    (HIGHEST_AT, 2),
    (LENGTH_AT, 4),
    (DESCRIPTOR_AT, 4),
    (VERSION_AT, 2 * TEXT),
    (FRAMEWORK_AT, TEXT),
];

type Shown<'a> = (Revisions, &'a str, &'a str, &'a str);

fn shown(app: App<'_>) -> Shown<'_> {
    (
        app.revisions(),
        app.version(),
        app.project_name(),
        app.framework(),
    )
}

fn verdict_at(image: &[u8], chip: u16) -> Result<Shown<'_>, ImageFault> {
    check(image, Revision::new(chip)).map(shown)
}

fn verdict(image: &[u8]) -> Result<Shown<'_>, ImageFault> {
    check(image, CHIP).map(shown)
}

fn revisions(lowest: u16, highest: Option<u16>) -> Revisions {
    Revisions {
        lowest: Revision::new(lowest),
        highest: highest.map(Revision::new),
    }
}

fn text_of<'a>(shown: Shown<'a>, field: Field) -> &'a str {
    match field {
        Field::Version => shown.1,
        Field::ProjectName => shown.2,
        Field::Framework => shown.3,
    }
}

fn text(bytes: &[u8]) -> [u8; TEXT] {
    let mut field = [0; TEXT];
    field[..bytes.len()].copy_from_slice(bytes);
    field
}

#[derive(Clone, Copy)]
struct Image {
    magic: u8,
    segments: u8,
    chip: u16,
    lowest: u16,
    highest: u16,
    length: u32,
    descriptor_magic: u32,
    version: [u8; TEXT],
    project_name: [u8; TEXT],
    framework: [u8; TEXT],
}

impl Image {
    fn built() -> Self {
        Self {
            magic: 0xE9,
            segments: 8,
            chip: 0x0012,
            lowest: 300,
            highest: 399,
            length: 0x0013_2D18,
            descriptor_magic: 0xABCD_5432,
            version: text(b"73ffa9c-dirty"),
            project_name: text(b"libespidf"),
            framework: text(b"v5.5.6"),
        }
    }

    fn bytes(&self) -> [u8; PREFIX] {
        let mut bytes = [0xA5; PREFIX];
        bytes[MAGIC_AT] = self.magic;
        bytes[SEGMENTS_AT] = self.segments;
        bytes[CHIP_AT..CHIP_AT + 2].copy_from_slice(&self.chip.to_le_bytes());
        bytes[LOWEST_AT..LOWEST_AT + 2].copy_from_slice(&self.lowest.to_le_bytes());
        bytes[HIGHEST_AT..HIGHEST_AT + 2].copy_from_slice(&self.highest.to_le_bytes());
        bytes[LENGTH_AT..LENGTH_AT + 4].copy_from_slice(&self.length.to_le_bytes());
        bytes[DESCRIPTOR_AT..DESCRIPTOR_AT + 4]
            .copy_from_slice(&self.descriptor_magic.to_le_bytes());
        bytes[VERSION_AT..VERSION_AT + TEXT].copy_from_slice(&self.version);
        bytes[PROJECT_NAME_AT..PROJECT_NAME_AT + TEXT].copy_from_slice(&self.project_name);
        bytes[FRAMEWORK_AT..FRAMEWORK_AT + TEXT].copy_from_slice(&self.framework);
        bytes
    }
}

fn built_with(change: impl FnOnce(&mut Image)) -> [u8; PREFIX] {
    let mut image = Image::built();
    change(&mut image);
    image.bytes()
}

fn built_shown<'a>(version: &'a str, project_name: &'a str, framework: &'a str) -> Shown<'a> {
    (revisions(300, Some(399)), version, project_name, framework)
}

#[test]
fn a_revision_keeps_its_full_count() {
    assert_eq!(CHIP.full(), 300);
    assert_eq!(Revision::new(301).full(), 301);
}

#[test]
fn built_images_pass_and_show_their_names() {
    assert_eq!(PREFIX_BYTES, PREFIX);
    assert_eq!(
        verdict(&BUILT_V5),
        Ok(built_shown("73ffa9c-dirty", "libespidf", "v5.5.6"))
    );
    assert_eq!(
        verdict(&BUILT_V6),
        Ok(built_shown("73ffa9c-dirty", "libespidf", "v6.1"))
    );
}

#[test]
fn an_image_laid_out_from_the_headers_passes_whatever_its_other_bytes_hold() {
    assert_eq!(
        verdict(&Image::built().bytes()),
        Ok(built_shown("73ffa9c-dirty", "libespidf", "v5.5.6"))
    );
    let expected = verdict(&BUILT_V5);
    for index in 0..PREFIX {
        if READ
            .iter()
            .any(|(start, length)| (*start..start + length).contains(&index))
        {
            continue;
        }
        let mut image = BUILT_V5;
        image[index] = !image[index];
        assert_eq!(verdict(&image), expected, "{index}");
    }
}

#[test]
fn the_image_opens_with_its_magic() {
    for magic in [0x00, 0xE8, 0xEA, 0x9E, 0xFF] {
        assert_eq!(
            verdict(&built_with(|image| image.magic = magic)),
            Err(ImageFault::Magic(magic)),
            "{magic:#04x}"
        );
    }
}

#[test]
fn the_image_names_the_esp32_p4() {
    for chip in [
        0x0000, 0x0002, 0x0005, 0x0009, 0x000C, 0x000D, 0x0010, 0x0011, 0x0013, 0x0014, 0x0017,
        0x0019, 0x001C, 0x0112, 0x1200, 0xFFFF,
    ] {
        assert_eq!(
            verdict(&built_with(|image| image.chip = chip)),
            Err(ImageFault::Chip(chip)),
            "{chip:#06x}"
        );
    }
}

#[test]
fn the_chip_revision_lies_between_the_revisions_that_the_image_accepts() {
    let old = |lowest, chip| {
        Err(ImageFault::OldChip {
            lowest: Revision::new(lowest),
            chip: Revision::new(chip),
        })
    };
    let new = |highest, chip| {
        Err(ImageFault::NewChip {
            highest: Revision::new(highest),
            chip: Revision::new(chip),
        })
    };
    for (lowest, highest, chip, expected) in [
        (300, 399, 0, old(300, 0)),
        (300, 399, 299, old(300, 299)),
        (300, 399, 300, Ok(revisions(300, Some(399)))),
        (300, 399, 399, Ok(revisions(300, Some(399)))),
        (300, 399, 400, new(399, 400)),
        (300, 0, 0xFFFF, Ok(revisions(300, None))),
        (300, 0xFFFF, 0xFFFF, Ok(revisions(300, None))),
        (300, 1, 300, new(1, 300)),
        (300, 0xFFFE, 0xFFFF, new(0xFFFE, 0xFFFF)),
        (0, 0, 0, Ok(revisions(0, None))),
        (0xFFFF, 0, 0xFFFE, old(0xFFFF, 0xFFFE)),
        (0xFFFF, 0, 0xFFFF, Ok(revisions(0xFFFF, None))),
        (400, 399, 399, old(400, 399)),
        (400, 399, 400, new(399, 400)),
        (0x2C01, 0, 300, old(0x2C01, 300)),
        (300, 0x8F01, 400, Ok(revisions(300, Some(0x8F01)))),
    ] {
        let image = built_with(|image| {
            image.lowest = lowest;
            image.highest = highest;
        });
        assert_eq!(
            verdict_at(&image, chip).map(|shown| shown.0),
            expected,
            "{lowest} to {highest} at {chip}"
        );
    }
}

#[test]
fn the_image_holds_1_to_16_segments() {
    for (segments, accepted) in [
        (0, false),
        (1, true),
        (2, true),
        (8, true),
        (16, true),
        (17, false),
        (255, false),
    ] {
        let expected = if accepted {
            Ok(built_shown("73ffa9c-dirty", "libespidf", "v5.5.6"))
        } else {
            Err(ImageFault::Segments(segments))
        };
        assert_eq!(
            verdict(&built_with(|image| image.segments = segments)),
            expected,
            "{segments}"
        );
    }
}

#[test]
fn the_first_segment_holds_the_whole_descriptor() {
    for (length, accepted) in [
        (0, false),
        (1, false),
        (255, false),
        (256, true),
        (0x0013_2D18, true),
        (0xFF00_0000, true),
    ] {
        let expected = if accepted {
            Ok(built_shown("73ffa9c-dirty", "libespidf", "v5.5.6"))
        } else {
            Err(ImageFault::FirstSegment(length))
        };
        assert_eq!(
            verdict(&built_with(|image| image.length = length)),
            expected,
            "{length:#x}"
        );
    }
}

#[test]
fn the_first_segment_opens_with_the_descriptor_magic() {
    for magic in [0, 0x3254_CDAB, 0xABCD_5433, 0xABCD_4432, 0xFFFF_FFFF] {
        assert_eq!(
            verdict(&built_with(|image| image.descriptor_magic = magic)),
            Err(ImageFault::DescriptorMagic(magic)),
            "{magic:#010x}"
        );
    }
}

#[test]
fn each_text_ends_with_a_zero_byte_inside_its_field() {
    let longest = "x".repeat(TEXT - 1);
    for (field, at) in FIELDS {
        let mut image = BUILT_V5;
        image[at..at + TEXT].copy_from_slice(&text(longest.as_bytes()));
        assert_eq!(
            verdict(&image).map(|shown| text_of(shown, field)),
            Ok(longest.as_str()),
            "{field:?}"
        );
        image[at + TEXT - 1] = b'x';
        assert_eq!(
            verdict(&image),
            Err(ImageFault::Unterminated(field)),
            "{field:?}"
        );
        image[at..at + TEXT].fill(0);
        assert_eq!(
            verdict(&image).map(|shown| text_of(shown, field)),
            Ok(""),
            "{field:?}"
        );
        image[at..at + 4].copy_from_slice(b"abc\0");
        image[at + 4..at + TEXT].fill(0xFF);
        assert_eq!(
            verdict(&image).map(|shown| text_of(shown, field)),
            Ok("abc"),
            "{field:?}"
        );
    }
}

#[test]
fn each_text_holds_printable_ascii_before_its_zero_byte() {
    for (field, at) in FIELDS {
        for byte in 1..=u8::MAX {
            for place in [0, TEXT - 2] {
                let mut image = BUILT_V5;
                image[at..at + TEXT].copy_from_slice(&text(&[b'x'; TEXT - 1]));
                image[at + place] = byte;
                let result = verdict(&image)
                    .map(|shown| text_of(shown, field).as_bytes().get(place).copied());
                if (0x20..=0x7E).contains(&byte) {
                    assert_eq!(result, Ok(Some(byte)), "{field:?} {byte:#04x} at {place}");
                } else {
                    assert_eq!(
                        result,
                        Err(ImageFault::Character { field, at: place }),
                        "{field:?} {byte:#04x} at {place}"
                    );
                }
            }
        }
        for (bytes, first) in [(&b"caf\xC3\xA9"[..], 3), (b"\x1b[2J", 0), (b"v1\x7f", 2)] {
            let mut image = BUILT_V5;
            image[at..at + TEXT].copy_from_slice(&text(bytes));
            assert_eq!(
                verdict(&image),
                Err(ImageFault::Character { field, at: first }),
                "{field:?} {bytes:?}"
            );
        }
    }
}

#[test]
fn a_cut_image_names_the_part_that_it_ends_inside() {
    for length in 0..PREFIX {
        let part = match length {
            0..24 => Part::Header,
            24..32 => Part::Segment,
            _ => Part::Descriptor,
        };
        assert_eq!(
            verdict(&BUILT_V5[..length]),
            Err(ImageFault::Truncated(part)),
            "{length}"
        );
    }
    let mut longer = BUILT_V5.to_vec();
    longer.extend([0xFF; 1024 - PREFIX]);
    assert_eq!(
        verdict(&longer),
        Ok(built_shown("73ffa9c-dirty", "libespidf", "v5.5.6"))
    );
}

#[test]
fn each_fault_shows_once_the_bytes_of_its_part_arrived() {
    let faults: [(ImageFault, [u8; PREFIX], usize); 11] = [
        (
            ImageFault::Magic(0),
            built_with(|image| image.magic = 0),
            24,
        ),
        (
            ImageFault::Chip(0x0009),
            built_with(|image| image.chip = 0x0009),
            24,
        ),
        (
            ImageFault::OldChip {
                lowest: Revision::new(301),
                chip: CHIP,
            },
            built_with(|image| image.lowest = 301),
            24,
        ),
        (
            ImageFault::NewChip {
                highest: Revision::new(299),
                chip: CHIP,
            },
            built_with(|image| image.highest = 299),
            24,
        ),
        (
            ImageFault::Segments(17),
            built_with(|image| image.segments = 17),
            24,
        ),
        (
            ImageFault::FirstSegment(255),
            built_with(|image| image.length = 255),
            32,
        ),
        (
            ImageFault::DescriptorMagic(0),
            built_with(|image| image.descriptor_magic = 0),
            PREFIX,
        ),
        (
            ImageFault::Unterminated(Field::Version),
            built_with(|image| image.version = [b'x'; TEXT]),
            PREFIX,
        ),
        (
            ImageFault::Character {
                field: Field::ProjectName,
                at: 1,
            },
            built_with(|image| image.project_name = text(b"k\tnob")),
            PREFIX,
        ),
        (
            ImageFault::Unterminated(Field::Framework),
            built_with(|image| image.framework = [b'v'; TEXT]),
            PREFIX,
        ),
        (
            ImageFault::Character {
                field: Field::Framework,
                at: 0,
            },
            built_with(|image| image.framework = text(b"\x80")),
            PREFIX,
        ),
    ];
    for (fault, image, arrived) in faults {
        let part = match arrived {
            24 => Part::Header,
            32 => Part::Segment,
            _ => Part::Descriptor,
        };
        assert_eq!(
            verdict(&image[..arrived - 1]),
            Err(ImageFault::Truncated(part)),
            "{fault:?}"
        );
        for length in arrived..=PREFIX {
            assert_eq!(
                verdict(&image[..length]),
                Err(fault),
                "{fault:?} at {length}"
            );
        }
    }
}

type Repair = (ImageFault, fn(&mut Image));

#[test]
fn the_first_fault_follows_the_order_of_the_check() {
    let mut image = Image {
        magic: 0x00,
        segments: 0,
        chip: 0x0009,
        lowest: 400,
        highest: 299,
        length: 255,
        descriptor_magic: 0,
        version: [b'x'; TEXT],
        project_name: text(b"\x07"),
        framework: [b'v'; TEXT],
    };
    let repairs: [Repair; 10] = [
        (ImageFault::Magic(0x00), |image| image.magic = 0xE9),
        (ImageFault::Chip(0x0009), |image| image.chip = 0x0012),
        (
            ImageFault::OldChip {
                lowest: Revision::new(400),
                chip: CHIP,
            },
            |image| image.lowest = 300,
        ),
        (
            ImageFault::NewChip {
                highest: Revision::new(299),
                chip: CHIP,
            },
            |image| image.highest = 399,
        ),
        (ImageFault::Segments(0), |image| image.segments = 1),
        (ImageFault::FirstSegment(255), |image| image.length = 256),
        (ImageFault::DescriptorMagic(0), |image| {
            image.descriptor_magic = 0xABCD_5432;
        }),
        (ImageFault::Unterminated(Field::Version), |image| {
            image.version = text(b"1.0");
        }),
        (
            ImageFault::Character {
                field: Field::ProjectName,
                at: 0,
            },
            |image| image.project_name = text(b"knob"),
        ),
        (ImageFault::Unterminated(Field::Framework), |image| {
            image.framework = text(b"v5.5.6");
        }),
    ];
    for (fault, repair) in repairs {
        assert_eq!(verdict(&image.bytes()), Err(fault));
        repair(&mut image);
    }
    assert_eq!(
        verdict(&image.bytes()),
        Ok(built_shown("1.0", "knob", "v5.5.6"))
    );
}

fn next(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

fn class(verdict: &Result<Shown<'_>, ImageFault>) -> &'static str {
    match verdict {
        Ok(_) => "accepted",
        Err(ImageFault::Truncated(_)) => "truncated",
        Err(ImageFault::Magic(_)) => "magic",
        Err(ImageFault::Chip(_)) => "chip",
        Err(ImageFault::OldChip { .. } | ImageFault::NewChip { .. }) => "revision",
        Err(ImageFault::Segments(_)) => "segments",
        Err(ImageFault::FirstSegment(_)) => "first segment",
        Err(ImageFault::DescriptorMagic(_)) => "descriptor magic",
        Err(ImageFault::Unterminated(_) | ImageFault::Character { .. }) => "text",
    }
}

#[test]
fn arbitrary_bytes_give_a_verdict_that_no_later_byte_changes() {
    let mut state = 0x2545_F491;
    let mut reached = BTreeSet::new();
    for round in 0..600 {
        let mut image = if round % 2 == 0 {
            BUILT_V5
        } else {
            [0; PREFIX]
        };
        let changes = 1 + next(&mut state) % 8;
        for _ in 0..changes {
            let index = next(&mut state) as usize % PREFIX;
            image[index] = next(&mut state).to_le_bytes()[0];
        }
        if round % 4 == 1 {
            for byte in &mut image {
                *byte = next(&mut state).to_le_bytes()[0];
            }
        }
        let whole = verdict(&image);
        reached.insert(class(&whole));
        for length in 0..PREFIX {
            let cut = verdict(&image[..length]);
            assert!(
                matches!(cut, Err(ImageFault::Truncated(_))) || cut == whole,
                "round {round} at {length}: {cut:?} against {whole:?}"
            );
        }
    }
    for expected in [
        "accepted",
        "magic",
        "chip",
        "revision",
        "segments",
        "descriptor magic",
        "text",
    ] {
        assert!(reached.contains(expected), "{expected} in {reached:?}");
    }
}

fn image_of(length: usize) -> Vec<u8> {
    let mut image = BUILT_V5.to_vec();
    image.extend((PREFIX..length).map(|index| index.to_le_bytes()[0]));
    image
}

#[test]
fn an_update_opens_with_a_length_that_holds_the_checked_bytes() -> Result<(), TransferFault> {
    for length in [0, 1, 287] {
        assert_eq!(
            Transfer::open(length),
            Err(TransferFault::Prefix { length }),
            "{length}"
        );
    }
    let limit = 7 * 1024 * 1024;
    for length in [limit + 1, u32::MAX] {
        assert_eq!(
            Transfer::open(length),
            Err(TransferFault::Long {
                length: limit,
                end: u64::from(length)
            })
        );
    }
    for length in [288, 600, limit - 1, limit] {
        let opened = Transfer::open(length)?;
        assert_eq!((opened.length(), opened.taken()), (length, 0), "{length}");
    }
    Ok(())
}

#[test]
fn the_chunks_arrive_in_order_up_to_the_opened_length() -> Result<(), TransferFault> {
    let image = image_of(600);
    let first = Transfer::open(600)?.take(0, &image[..300], CHIP)?;
    assert_eq!(first.taken(), 300);
    for offset in [0, 299, 301, 600] {
        assert_eq!(
            first.take(offset, &image[300..400], CHIP),
            Err(TransferFault::Order {
                expected: 300,
                offset
            }),
            "{offset}"
        );
    }
    let longer = [&image[300..], &[0x00]].concat();
    assert_eq!(
        first.take(300, &longer, CHIP),
        Err(TransferFault::Long {
            length: 600,
            end: 601
        })
    );
    let whole = first.take(300, &image[300..], CHIP)?;
    assert_eq!((whole.length(), whole.taken()), (600, 600));
    assert_eq!(
        whole.take(600, &[0x00], CHIP),
        Err(TransferFault::Long {
            length: 600,
            end: 601
        })
    );
    Ok(())
}

#[test]
fn the_first_chunk_carries_the_checked_bytes_and_passes_the_check_for_the_chip()
-> Result<(), TransferFault> {
    let opened = Transfer::open(600)?;
    let other_chip = built_with(|image| image.chip = 0x0005);
    let cases: [(&[u8], u16, ImageFault); 4] = [
        (
            &BUILT_V5[..PREFIX - 1],
            300,
            ImageFault::Truncated(Part::Descriptor),
        ),
        (&other_chip, 300, ImageFault::Chip(0x0005)),
        (
            &BUILT_V5,
            400,
            ImageFault::NewChip {
                highest: Revision::new(399),
                chip: Revision::new(400),
            },
        ),
        (
            &BUILT_V5,
            299,
            ImageFault::OldChip {
                lowest: Revision::new(300),
                chip: Revision::new(299),
            },
        ),
    ];
    for (chunk, chip, fault) in cases {
        assert_eq!(
            opened.take(0, chunk, Revision::new(chip)),
            Err(TransferFault::Image(fault)),
            "{fault:?}"
        );
    }
    let first = opened.take(0, &BUILT_V5, Revision::new(399))?;
    assert_eq!(first.taken(), 288);
    let rest = first.take(288, &[0x00; 312], Revision::new(0))?;
    assert_eq!(rest.taken(), 600, "the check reads the first chunk alone");
    Ok(())
}

#[test]
fn an_image_finishes_once_it_holds_its_opened_length() -> Result<(), TransferFault> {
    let image = image_of(600);
    let opened = Transfer::open(600)?;
    assert_eq!(
        opened.finish(),
        Err(TransferFault::Short {
            length: 600,
            taken: 0
        })
    );
    let first = opened.take(0, &image[..300], CHIP)?;
    assert_eq!(
        first.finish(),
        Err(TransferFault::Short {
            length: 600,
            taken: 300
        })
    );
    let complete = first.take(300, &image[300..], CHIP)?.finish()?;
    for (verified, current, eligible) in [
        (true, true, true),
        (false, true, false),
        (true, false, false),
        (false, false, false),
    ] {
        assert_eq!(complete.can_activate(verified, current), eligible);
    }
    Ok(())
}

#[test]
fn a_running_image_shows_reads_that_grow_at_each_statement_and_waits_that_grow() {
    let at = |reads, waits| Progress { reads, waits };
    assert!(proven(&[at(3000, 150), at(6000, 300), at(9000, 450)]));
    assert!(
        proven(&[at(3000, 150), at(6000, 150), at(9000, 151)]),
        "waits that grow from the first statement to the last"
    );
    for (statements, why) in [
        (
            [at(3000, 150), at(3000, 300), at(9000, 450)],
            "reads that stand still between the first two statements",
        ),
        (
            [at(3000, 150), at(6000, 300), at(6000, 450)],
            "reads that stand still between the last two statements",
        ),
        (
            [at(9000, 150), at(6000, 300), at(9500, 450)],
            "reads that fall",
        ),
        (
            [at(3000, 150), at(6000, 300), at(9000, 150)],
            "waits that stand still from the first statement to the last",
        ),
        (
            [at(0, 0), at(0, 0), at(0, 0)],
            "a program whose counts never moved",
        ),
    ] {
        assert!(!proven(&statements), "{why}");
    }
}
