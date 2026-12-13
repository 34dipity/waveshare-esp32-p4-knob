pub const HEADER_BYTES: usize = 24;
pub const SEGMENT_HEADER_BYTES: usize = 8;
pub const DESCRIPTOR_BYTES: usize = 256;
pub const PREFIX_BYTES: usize = HEADER_BYTES + SEGMENT_HEADER_BYTES + DESCRIPTOR_BYTES;
pub const IMAGE_MAGIC: u8 = 0xE9;
pub const ESP32P4: u16 = 0x0012;
pub const MOST_SEGMENTS: u8 = 16;
pub const DESCRIPTOR_MAGIC: u32 = 0xABCD_5432;
pub const TEXT_BYTES: usize = 32;
pub const SEGMENT_COUNT_AT: usize = 1;
pub const CHIP_AT: usize = 12;
pub const SEGMENT_LENGTH_AT: usize = 4;

const MAGIC_AT: usize = 0;
const LOWEST_AT: usize = 15;
const HIGHEST_AT: usize = 17;
const VERSION_AT: usize = 16;
const PROJECT_NAME_AT: usize = 48;
const FRAMEWORK_AT: usize = 112;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Revision(u16);

impl Revision {
    #[must_use]
    pub const fn new(full: u16) -> Self {
        Self(full)
    }

    #[must_use]
    pub const fn full(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revisions {
    pub lowest: Revision,
    pub highest: Option<Revision>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Header,
    Segment,
    Descriptor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Version,
    ProjectName,
    Framework,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFault {
    Truncated(Part),
    Magic(u8),
    Chip(u16),
    OldChip { lowest: Revision, chip: Revision },
    NewChip { highest: Revision, chip: Revision },
    Segments(u8),
    FirstSegment(u32),
    DescriptorMagic(u32),
    Unterminated(Field),
    Character { field: Field, at: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct App<'a> {
    revisions: Revisions,
    version: &'a str,
    project_name: &'a str,
    framework: &'a str,
}

impl<'a> App<'a> {
    #[must_use]
    pub const fn revisions(&self) -> Revisions {
        self.revisions
    }

    #[must_use]
    pub const fn version(&self) -> &'a str {
        self.version
    }

    #[must_use]
    pub const fn project_name(&self) -> &'a str {
        self.project_name
    }

    #[must_use]
    pub const fn framework(&self) -> &'a str {
        self.framework
    }
}

pub fn check(image: &[u8], chip: Revision) -> Result<App<'_>, ImageFault> {
    let (header, rest) = image
        .split_first_chunk::<HEADER_BYTES>()
        .ok_or(ImageFault::Truncated(Part::Header))?;
    if header[MAGIC_AT] != IMAGE_MAGIC {
        return Err(ImageFault::Magic(header[MAGIC_AT]));
    }
    let id = u16::from_le_bytes([header[CHIP_AT], header[CHIP_AT + 1]]);
    if id != ESP32P4 {
        return Err(ImageFault::Chip(id));
    }
    let revisions = Revisions {
        lowest: Revision(u16::from_le_bytes([
            header[LOWEST_AT],
            header[LOWEST_AT + 1],
        ])),
        highest: match u16::from_le_bytes([header[HIGHEST_AT], header[HIGHEST_AT + 1]]) {
            0 | u16::MAX => None,
            highest => Some(Revision(highest)),
        },
    };
    if chip < revisions.lowest {
        return Err(ImageFault::OldChip {
            lowest: revisions.lowest,
            chip,
        });
    }
    if let Some(highest) = revisions.highest.filter(|highest| chip > *highest) {
        return Err(ImageFault::NewChip { highest, chip });
    }
    let segments = header[SEGMENT_COUNT_AT];
    if !(1..=MOST_SEGMENTS).contains(&segments) {
        return Err(ImageFault::Segments(segments));
    }
    let (segment, rest) = rest
        .split_first_chunk::<SEGMENT_HEADER_BYTES>()
        .ok_or(ImageFault::Truncated(Part::Segment))?;
    let length = u32::from_le_bytes([
        segment[SEGMENT_LENGTH_AT],
        segment[SEGMENT_LENGTH_AT + 1],
        segment[SEGMENT_LENGTH_AT + 2],
        segment[SEGMENT_LENGTH_AT + 3],
    ]);
    if length < DESCRIPTOR_BYTES as u32 {
        return Err(ImageFault::FirstSegment(length));
    }
    let descriptor = rest
        .first_chunk::<DESCRIPTOR_BYTES>()
        .ok_or(ImageFault::Truncated(Part::Descriptor))?;
    let magic = u32::from_le_bytes([descriptor[0], descriptor[1], descriptor[2], descriptor[3]]);
    if magic != DESCRIPTOR_MAGIC {
        return Err(ImageFault::DescriptorMagic(magic));
    }
    Ok(App {
        revisions,
        version: text(
            &descriptor[VERSION_AT..VERSION_AT + TEXT_BYTES],
            Field::Version,
        )?,
        project_name: text(
            &descriptor[PROJECT_NAME_AT..PROJECT_NAME_AT + TEXT_BYTES],
            Field::ProjectName,
        )?,
        framework: text(
            &descriptor[FRAMEWORK_AT..FRAMEWORK_AT + TEXT_BYTES],
            Field::Framework,
        )?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Transfer {
    length: u32,
    taken: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferFault {
    Prefix { length: u32 },
    Order { expected: u32, offset: u32 },
    Long { length: u32, end: u64 },
    Image(ImageFault),
    Short { length: u32, taken: u32 },
}

pub const SLOT_BYTES: u32 = 7 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Complete(());

impl Complete {
    #[must_use]
    pub const fn can_activate(self, verified: bool, current: bool) -> bool {
        verified && current
    }
}

impl Transfer {
    pub const fn open(length: u32) -> Result<Self, TransferFault> {
        if length < PREFIX_BYTES as u32 {
            Err(TransferFault::Prefix { length })
        } else if length > SLOT_BYTES {
            Err(TransferFault::Long {
                length: SLOT_BYTES,
                end: length as u64,
            })
        } else {
            Ok(Self { length, taken: 0 })
        }
    }

    #[must_use]
    pub const fn length(self) -> u32 {
        self.length
    }

    #[must_use]
    pub const fn taken(self) -> u32 {
        self.taken
    }

    pub fn take(self, offset: u32, chunk: &[u8], chip: Revision) -> Result<Self, TransferFault> {
        if offset != self.taken {
            return Err(TransferFault::Order {
                expected: self.taken,
                offset,
            });
        }
        let end = u64::from(offset).saturating_add(chunk.len() as u64);
        let taken = u32::try_from(end)
            .ok()
            .filter(|taken| *taken <= self.length)
            .ok_or(TransferFault::Long {
                length: self.length,
                end,
            })?;
        if self.taken == 0 {
            check(chunk, chip).map_err(TransferFault::Image)?;
        }
        Ok(Self {
            length: self.length,
            taken,
        })
    }

    pub const fn finish(self) -> Result<Complete, TransferFault> {
        if self.taken < self.length {
            Err(TransferFault::Short {
                length: self.length,
                taken: self.taken,
            })
        } else {
            Ok(Complete(()))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub reads: u32,
    pub waits: u32,
}

pub const PROOF_STATEMENTS: usize = 3;

#[must_use]
pub fn proven(statements: &[Progress; PROOF_STATEMENTS]) -> bool {
    let reads_grow = statements
        .windows(2)
        .all(|pair| matches!(pair, [earlier, later] if later.reads > earlier.reads));
    let [first, .., last] = statements;
    reads_grow && last.waits > first.waits
}

fn text(bytes: &[u8], field: Field) -> Result<&str, ImageFault> {
    let length = bytes
        .iter()
        .position(|byte| *byte == 0)
        .ok_or(ImageFault::Unterminated(field))?;
    let text = &bytes[..length];
    if let Some(at) = text.iter().position(|byte| !matches!(byte, 0x20..=0x7E)) {
        return Err(ImageFault::Character { field, at });
    }
    core::str::from_utf8(text).map_err(|error| ImageFault::Character {
        field,
        at: error.valid_up_to(),
    })
}
