use crate::icon::{Icon, IconSize};

const TEXT: &[u8] = include_bytes!("../assets/generated/text.bin");
const ICONS: &[u8] = include_bytes!("../assets/generated/icons.bin");

pub(crate) const CHARACTERS: usize = 95;
pub(crate) const FACES: usize = 4;
const MAGIC_BYTES: usize = 4;
const COUNT_BYTES: usize = 2;
const LINE_BYTES: usize = 6;
const SYMBOL_BYTES: usize = 14;
const FACE_BYTES: usize = LINE_BYTES + CHARACTERS * SYMBOL_BYTES;
const TEXT_COVERAGE: usize = MAGIC_BYTES + COUNT_BYTES + FACES * FACE_BYTES;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Symbol {
    pub(crate) advance: u16,
    pub(crate) width: u16,
    pub(crate) height: u16,
    pub(crate) left: i16,
    pub(crate) top: i16,
    offset: u32,
}

impl Symbol {
    const BLANK: Self = Self {
        advance: 0,
        width: 0,
        height: 0,
        left: 0,
        top: 0,
        offset: 0,
    };

    const fn coverage_bytes(self) -> usize {
        self.width as usize * self.height as usize
    }

    pub(crate) fn coverage(self) -> &'static [u8] {
        let start = TEXT_COVERAGE + self.offset as usize;
        TEXT.get(start..start + self.coverage_bytes())
            .unwrap_or(&[])
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Face {
    pub(crate) em_px: u16,
    pub(crate) ascent: u16,
    pub(crate) descent: u16,
    pub(crate) symbols: [Symbol; CHARACTERS],
}

pub(crate) static TEXT_FACES: [Face; FACES] = faces();

const fn word(table: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([table[at], table[at + 1]])
}

const fn starts_with(table: &[u8], magic: &[u8; MAGIC_BYTES]) -> bool {
    let mut index = 0;
    while index < MAGIC_BYTES {
        if table.len() <= index || table[index] != magic[index] {
            return false;
        }
        index += 1;
    }
    true
}

const fn faces() -> [Face; FACES] {
    assert!(
        starts_with(TEXT, b"P4KT"),
        "the text table has another magic"
    );
    assert!(
        TEXT.len() >= TEXT_COVERAGE,
        "the text table ends inside its faces"
    );
    assert!(
        TEXT[MAGIC_BYTES] as usize == FACES && TEXT[MAGIC_BYTES + 1] as usize == CHARACTERS,
        "the text table holds another number of faces or characters"
    );
    let mut faces = [Face {
        em_px: 0,
        ascent: 0,
        descent: 0,
        symbols: [Symbol::BLANK; CHARACTERS],
    }; FACES];
    let mut face = 0;
    while face < FACES {
        let line = MAGIC_BYTES + COUNT_BYTES + face * FACE_BYTES;
        faces[face].em_px = word(TEXT, line);
        faces[face].ascent = word(TEXT, line + 2);
        faces[face].descent = word(TEXT, line + 4);
        let mut character = 0;
        while character < CHARACTERS {
            let at = line + LINE_BYTES + character * SYMBOL_BYTES;
            let symbol = Symbol {
                advance: word(TEXT, at),
                width: word(TEXT, at + 2),
                height: word(TEXT, at + 4),
                left: word(TEXT, at + 6) as i16,
                top: word(TEXT, at + 8) as i16,
                offset: u32::from_le_bytes([
                    TEXT[at + 10],
                    TEXT[at + 11],
                    TEXT[at + 12],
                    TEXT[at + 13],
                ]),
            };
            assert!(
                TEXT_COVERAGE + symbol.offset as usize + symbol.coverage_bytes() <= TEXT.len(),
                "the coverage of a character leaves the text table"
            );
            faces[face].symbols[character] = symbol;
            character += 1;
        }
        face += 1;
    }
    faces
}

const ICON_COUNT: usize = Icon::ALL.len();
const SIZE_COUNT: usize = IconSize::ALL.len();
const ICON_COVERAGE: usize = icon_coverage();

const fn icon_coverage() -> usize {
    assert!(
        starts_with(ICONS, b"P4KI"),
        "the icon table has another magic"
    );
    assert!(
        ICONS[MAGIC_BYTES] as usize == ICON_COUNT && ICONS[MAGIC_BYTES + 1] as usize == SIZE_COUNT,
        "the icon table holds another number of icons or sizes"
    );
    let mut at = MAGIC_BYTES + COUNT_BYTES;
    let mut size = 0;
    let mut coverage = 0;
    while size < SIZE_COUNT {
        let side = IconSize::ALL[size].px();
        assert!(
            word(ICONS, at) == side,
            "the icon table holds another icon size"
        );
        coverage += ICON_COUNT * side as usize * side as usize;
        at += 2;
        size += 1;
    }
    let mut icon = 0;
    while icon < ICON_COUNT {
        let name = Icon::ALL[icon].name().as_bytes();
        assert!(
            ICONS[at] as usize == name.len(),
            "the icon table names another icon"
        );
        let mut index = 0;
        while index < name.len() {
            assert!(
                ICONS[at + 1 + index] == name[index],
                "the icon table names another icon"
            );
            index += 1;
        }
        at += 1 + name.len();
        icon += 1;
    }
    assert!(
        at + coverage == ICONS.len(),
        "the icon table holds another amount of coverage"
    );
    at
}

pub(crate) fn icon(icon: Icon, size: IconSize) -> &'static [u8] {
    let side = usize::from(size.px());
    let before: usize = IconSize::ALL
        .iter()
        .take_while(|other| **other != size)
        .map(|other| ICON_COUNT * usize::from(other.px()) * usize::from(other.px()))
        .sum();
    let start = ICON_COVERAGE + before + icon as usize * side * side;
    ICONS.get(start..start + side * side).unwrap_or(&[])
}
