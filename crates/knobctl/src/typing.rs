use device_core::hid::{KeyCode, Modifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Us,
    Jis,
}

#[must_use]
pub fn stroke(character: char, layout: Layout) -> Option<(Modifiers, KeyCode)> {
    let byte = u8::try_from(u32::from(character)).ok()?;
    let (shift, usage) = match byte {
        b'a'..=b'z' => (false, 0x04 + (byte - b'a')),
        b'A'..=b'Z' => (true, 0x04 + (byte - b'A')),
        b'1'..=b'9' => (false, 0x1E + (byte - b'1')),
        b'0' => (false, 0x27),
        b' ' => (false, 0x2C),
        b'!' => (true, 0x1E),
        b'#' => (true, 0x20),
        b'$' => (true, 0x21),
        b'%' => (true, 0x22),
        b'-' => (false, 0x2D),
        b';' => (false, 0x33),
        b',' => (false, 0x36),
        b'<' => (true, 0x36),
        b'.' => (false, 0x37),
        b'>' => (true, 0x37),
        b'/' => (false, 0x38),
        b'?' => (true, 0x38),
        other => match layout {
            Layout::Us => american(other)?,
            Layout::Jis => japanese(other)?,
        },
    };
    let modifiers = if shift {
        Modifiers::LEFT_SHIFT
    } else {
        Modifiers::NONE
    };
    KeyCode::new(usage).map(|key| (modifiers, key))
}

const fn american(byte: u8) -> Option<(bool, u8)> {
    Some(match byte {
        b'@' => (true, 0x1F),
        b'^' => (true, 0x23),
        b'&' => (true, 0x24),
        b'*' => (true, 0x25),
        b'(' => (true, 0x26),
        b')' => (true, 0x27),
        b'_' => (true, 0x2D),
        b'=' => (false, 0x2E),
        b'+' => (true, 0x2E),
        b'[' => (false, 0x2F),
        b'{' => (true, 0x2F),
        b']' => (false, 0x30),
        b'}' => (true, 0x30),
        b'\\' => (false, 0x31),
        b'|' => (true, 0x31),
        b':' => (true, 0x33),
        b'\'' => (false, 0x34),
        b'"' => (true, 0x34),
        b'`' => (false, 0x35),
        b'~' => (true, 0x35),
        _ => return None,
    })
}

const fn japanese(byte: u8) -> Option<(bool, u8)> {
    Some(match byte {
        b'"' => (true, 0x1F),
        b'&' => (true, 0x23),
        b'\'' => (true, 0x24),
        b'(' => (true, 0x25),
        b')' => (true, 0x26),
        b'=' => (true, 0x2D),
        b'^' => (false, 0x2E),
        b'~' => (true, 0x2E),
        b'|' => (true, 0x89),
        b'@' => (false, 0x2F),
        b'`' => (true, 0x2F),
        b'[' => (false, 0x30),
        b'{' => (true, 0x30),
        b']' => (false, 0x32),
        b'}' => (true, 0x32),
        b'+' => (true, 0x33),
        b':' => (false, 0x34),
        b'*' => (true, 0x34),
        _ => return None,
    })
}
