use crate::Room;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CobsFault {
    Zero,
    Truncated,
}

const FULL_CODE: u8 = 0xFF;

#[must_use]
pub const fn encoded_capacity(length: usize) -> usize {
    length + length / 254 + 1
}

pub(crate) struct Encoder<'o> {
    out: &'o mut [u8],
    code_at: usize,
    write: usize,
    code: u8,
    closed: bool,
}

impl<'o> Encoder<'o> {
    pub(crate) const fn new(out: &'o mut [u8]) -> Self {
        Self {
            out,
            code_at: 0,
            write: 1,
            code: 1,
            closed: false,
        }
    }

    pub(crate) fn push(&mut self, byte: u8) -> Result<(), Room> {
        if self.closed {
            self.closed = false;
            self.open();
        }
        if byte == 0 {
            self.close()?;
            self.open();
            return Ok(());
        }
        *self.out.get_mut(self.write).ok_or(Room)? = byte;
        self.write += 1;
        self.code += 1;
        if self.code == FULL_CODE {
            self.close()?;
            self.closed = true;
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<usize, Room> {
        if !self.closed {
            self.close()?;
        }
        Ok(self.write)
    }

    fn close(&mut self) -> Result<(), Room> {
        *self.out.get_mut(self.code_at).ok_or(Room)? = self.code;
        Ok(())
    }

    fn open(&mut self) {
        self.code_at = self.write;
        self.write += 1;
        self.code = 1;
    }
}

pub fn encode(input: &[u8], out: &mut [u8]) -> Result<usize, Room> {
    let mut encoder = Encoder::new(out);
    for &byte in input {
        encoder.push(byte)?;
    }
    encoder.finish()
}

pub fn decode_in_place(buffer: &mut [u8]) -> Result<usize, CobsFault> {
    let mut read = 0;
    let mut write = 0;
    while let Some(&code) = buffer.get(read) {
        if code == 0 {
            return Err(CobsFault::Zero);
        }
        read += 1;
        let end = read + usize::from(code) - 1;
        if end > buffer.len() {
            return Err(CobsFault::Truncated);
        }
        while read < end {
            let byte = buffer.get(read).copied().ok_or(CobsFault::Truncated)?;
            if byte == 0 {
                return Err(CobsFault::Zero);
            }
            *buffer.get_mut(write).ok_or(CobsFault::Truncated)? = byte;
            read += 1;
            write += 1;
        }
        if code != FULL_CODE && read < buffer.len() {
            *buffer.get_mut(write).ok_or(CobsFault::Truncated)? = 0;
            write += 1;
        }
    }
    Ok(write)
}
