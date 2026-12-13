use crate::{
    canvas::{Canvas, Ink},
    geometry::{Length, Position},
    tables::{Face, Symbol, TEXT_FACES},
};

const ADVANCE_UNITS: i32 = 64;
const FIRST: char = ' ';
const LAST: char = '~';
const UNKNOWN: char = '?';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    Caption,
    Body,
    Title,
    Value,
}

impl TextStyle {
    pub const ALL: [Self; 4] = [Self::Caption, Self::Body, Self::Title, Self::Value];

    const fn face(self) -> &'static Face {
        &TEXT_FACES[self as usize]
    }

    fn symbol(self, character: char) -> Symbol {
        let shown = if (FIRST..=LAST).contains(&character) {
            character
        } else {
            UNKNOWN
        };
        self.face().symbols[shown as usize - FIRST as usize]
    }

    #[must_use]
    pub const fn em_px(self) -> u16 {
        self.face().em_px
    }

    #[must_use]
    pub const fn ascent(self) -> u16 {
        self.face().ascent
    }

    #[must_use]
    pub const fn descent(self) -> u16 {
        self.face().descent
    }

    #[must_use]
    pub fn width(self, text: &str) -> u16 {
        self.columns(text.chars())
    }

    fn columns(self, characters: impl Iterator<Item = char>) -> u16 {
        let units: u32 = characters
            .map(|character| u32::from(self.symbol(character).advance))
            .sum();
        u16::try_from(units.div_ceil(ADVANCE_UNITS.unsigned_abs())).unwrap_or(u16::MAX)
    }
}

const CUT: &str = "...";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Middle,
    End,
}

const fn pixel(length: Length) -> i32 {
    (length.units() + Length::UNITS / 2).div_euclid(Length::UNITS)
}

impl Canvas<'_> {
    pub fn text(&mut self, style: TextStyle, text: &str, at: Position, align: Align, ink: Ink) {
        self.line(style, text.chars(), at, align, ink);
    }

    pub(crate) fn line(
        &mut self,
        style: TextStyle,
        characters: impl Iterator<Item = char> + Clone,
        at: Position,
        align: Align,
        ink: Ink,
    ) {
        let width = i32::from(style.columns(characters.clone()));
        let start = pixel(at.x)
            - match align {
                Align::Start => 0,
                Align::Middle => width / 2,
                Align::End => width,
            };
        let baseline = pixel(at.y);
        let mut pen = 0;
        for character in characters {
            let symbol = style.symbol(character);
            let left = start + (pen + ADVANCE_UNITS / 2).div_euclid(ADVANCE_UNITS);
            self.stamp(
                symbol.coverage(),
                usize::from(symbol.width),
                left.saturating_add(i32::from(symbol.left)),
                baseline.saturating_add(i32::from(symbol.top)),
                ink,
            );
            pen += i32::from(symbol.advance);
        }
    }

    pub fn text_within(
        &mut self,
        styles: &[TextStyle],
        text: &str,
        at: Position,
        align: Align,
        width: u16,
        ink: Ink,
    ) {
        if let Some(style) = styles.iter().find(|style| style.width(text) <= width) {
            self.text(*style, text, at, align, ink);
            return;
        }
        self.mark_cut();
        let Some(style) = styles.last().copied() else {
            return;
        };
        let shown = |kept: usize| text.chars().take(kept).chain(CUT.chars());
        let kept = (0..text.chars().count())
            .rev()
            .find(|kept| style.columns(shown(*kept)) <= width);
        if let Some(kept) = kept {
            self.line(style, shown(kept), at, align, ink);
        }
    }

    pub(crate) fn stamp(&mut self, coverage: &[u8], width: usize, left: i32, top: i32, ink: Ink) {
        if width == 0 {
            return;
        }
        for (row, line) in (0_i32..).zip(coverage.chunks_exact(width)) {
            for (column, level) in (0_i32..).zip(line) {
                if *level != 0 {
                    self.blend(
                        left.saturating_add(column),
                        top.saturating_add(row),
                        ink,
                        *level,
                    );
                }
            }
        }
    }
}
