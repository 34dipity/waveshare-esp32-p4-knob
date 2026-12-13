use crate::binding::ProfileFault;

pub const HEADER_BYTES: usize = 7;
pub const CHECKSUM_BYTES: usize = 4;
const MAGIC_BYTES: usize = 4;
const FORMAT_AT: usize = 4;
const LENGTH_AT: usize = 5;
const CRC_POLYNOMIAL: u32 = 0xEDB8_8320;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordFault {
    Truncated,
    Magic,
    Format(u8),
    Trailing,
    Checksum,
    Capacity,
    Tag(u8),
    Icon(u8),
    Flags(u8),
    Usage,
    Text,
    Release,
    Leftover,
    Profile(ProfileFault),
    Room,
}

#[must_use]
pub const fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    let mut rest = bytes;
    while let [first, tail @ ..] = rest {
        crc ^= *first as u32;
        crc = shift(shift(shift(shift(shift(shift(shift(shift(crc))))))));
        rest = tail;
    }
    !crc
}

const fn shift(crc: u32) -> u32 {
    if crc & 1 == 1 {
        (crc >> 1) ^ CRC_POLYNOMIAL
    } else {
        crc >> 1
    }
}

pub(crate) struct Writer<'a> {
    out: &'a mut [u8],
    at: usize,
    full: bool,
}

impl Writer<'_> {
    pub(crate) fn byte(&mut self, value: u8) {
        match self.out.get_mut(self.at) {
            Some(slot) => {
                *slot = value;
                self.at += 1;
            }
            None => self.full = true,
        }
    }

    pub(crate) fn bytes(&mut self, values: &[u8]) {
        for value in values {
            self.byte(*value);
        }
    }
}

pub(crate) fn write(
    out: &mut [u8],
    magic: [u8; MAGIC_BYTES],
    format: u8,
    fill: impl FnOnce(&mut Writer<'_>),
) -> Result<usize, RecordFault> {
    let mut writer = Writer {
        out,
        at: 0,
        full: false,
    };
    writer.bytes(&magic);
    writer.byte(format);
    writer.bytes(&[0, 0]);
    fill(&mut writer);
    let Writer { out, at: end, full } = writer;
    let body = end
        .checked_sub(HEADER_BYTES)
        .and_then(|body| u16::try_from(body).ok());
    let (Some(body), false) = (body, full) else {
        return Err(RecordFault::Room);
    };
    out.get_mut(LENGTH_AT..HEADER_BYTES)
        .ok_or(RecordFault::Room)?
        .copy_from_slice(&body.to_le_bytes());
    let checksum = crc32(out.get(FORMAT_AT..end).ok_or(RecordFault::Room)?);
    out.get_mut(end..end + CHECKSUM_BYTES)
        .ok_or(RecordFault::Room)?
        .copy_from_slice(&checksum.to_le_bytes());
    Ok(end + CHECKSUM_BYTES)
}

pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn byte(&mut self) -> Result<u8, RecordFault> {
        let (first, rest) = self.rest.split_first().ok_or(RecordFault::Truncated)?;
        self.rest = rest;
        Ok(*first)
    }

    pub(crate) fn bytes(&mut self, count: usize) -> Result<&'a [u8], RecordFault> {
        let (taken, rest) = self
            .rest
            .split_at_checked(count)
            .ok_or(RecordFault::Truncated)?;
        self.rest = rest;
        Ok(taken)
    }

    pub(crate) fn finish(self) -> Result<(), RecordFault> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(RecordFault::Leftover)
        }
    }
}

pub(crate) fn open(
    bytes: &[u8],
    magic: [u8; MAGIC_BYTES],
    format: u8,
) -> Result<Reader<'_>, RecordFault> {
    let header: &[u8; HEADER_BYTES] = bytes.first_chunk().ok_or(RecordFault::Truncated)?;
    let [m0, m1, m2, m3, tag, length_low, length_high] = *header;
    if [m0, m1, m2, m3] != magic {
        return Err(RecordFault::Magic);
    }
    if tag != format {
        return Err(RecordFault::Format(tag));
    }
    let end = HEADER_BYTES + usize::from(u16::from_le_bytes([length_low, length_high]));
    let stored: [u8; CHECKSUM_BYTES] = bytes
        .get(end..end + CHECKSUM_BYTES)
        .and_then(|stored| stored.try_into().ok())
        .ok_or(RecordFault::Truncated)?;
    if bytes.len() > end + CHECKSUM_BYTES {
        return Err(RecordFault::Trailing);
    }
    let covered = bytes.get(FORMAT_AT..end).ok_or(RecordFault::Truncated)?;
    if crc32(covered) != u32::from_le_bytes(stored) {
        return Err(RecordFault::Checksum);
    }
    Ok(Reader {
        rest: bytes.get(HEADER_BYTES..end).ok_or(RecordFault::Truncated)?,
    })
}
