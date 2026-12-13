use std::fmt;

use ab_glyph::{Font, FontRef, Point, PxScale, ScaleFont, VariableFont, point};
use ab_glyph_rasterizer::Rasterizer;
use svgtypes::{SimplePathSegment, SimplifyingPathParser};

pub const FIRST_CHARACTER: char = ' ';
pub const LAST_CHARACTER: char = '~';
pub const ADVANCE_UNITS: u16 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub name: &'static str,
    pub em_px: u16,
    pub weight: u16,
}

pub const STYLES: [Style; 4] = [
    Style {
        name: "CAPTION",
        em_px: 28,
        weight: 500,
    },
    Style {
        name: "BODY",
        em_px: 36,
        weight: 500,
    },
    Style {
        name: "TITLE",
        em_px: 48,
        weight: 500,
    },
    Style {
        name: "VALUE",
        em_px: 112,
        weight: 400,
    },
];

pub const ICON_SIZES: [u16; 2] = [56, 112];
pub const TEXT_MAGIC: [u8; 4] = *b"P4KT";
pub const ICON_MAGIC: [u8; 4] = *b"P4KI";
const VIEW_BOX: &str = "viewBox=\"0 -960 960 960\"";
const VIEW_BOX_SIDE: f32 = 960.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub advance: u16,
    pub width: u16,
    pub height: u16,
    pub left: i16,
    pub top: i16,
    pub coverage: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub style: Style,
    pub ascent: i16,
    pub descent: i16,
    pub symbols: Vec<Symbol>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetFault {
    Font(String),
    MissingCharacter {
        style: &'static str,
        character: char,
    },
    UnequalDigits {
        style: &'static str,
        first: (char, u16),
        other: (char, u16),
    },
    ViewBox {
        icon: String,
    },
    NoPath {
        icon: String,
    },
    Path {
        icon: String,
        detail: String,
    },
    IconName {
        icon: String,
    },
    Drift {
        file: String,
    },
    Layout(String),
}

impl fmt::Display for AssetFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Font(detail) => write!(formatter, "the pinned font is unreadable: {detail}"),
            Self::MissingCharacter { style, character } => write!(
                formatter,
                "the pinned font has no outline for {character:?} in the {style} style"
            ),
            Self::UnequalDigits {
                style,
                first,
                other,
            } => write!(
                formatter,
                "the {style} digits {:?} and {:?} advance by {} and {} units, so numbers would shift",
                first.0, other.0, first.1, other.1
            ),
            Self::ViewBox { icon } => write!(
                formatter,
                "icon {icon} needs the view box {VIEW_BOX}, which the pinned set uses"
            ),
            Self::NoPath { icon } => write!(formatter, "icon {icon} holds no path"),
            Self::Path { icon, detail } => {
                write!(formatter, "icon {icon} has unreadable path data: {detail}")
            }
            Self::IconName { icon } => write!(
                formatter,
                "icon file name {icon} needs lowercase words joined by underscores"
            ),
            Self::Drift { file } => write!(
                formatter,
                "{file} differs from a new generation; run `mise x -- just assets`"
            ),
            Self::Layout(detail) => write!(formatter, "the coverage table has no layout: {detail}"),
        }
    }
}

impl std::error::Error for AssetFault {}

#[must_use]
pub fn level(coverage: f32) -> u8 {
    if coverage.is_nan() {
        0
    } else {
        (coverage.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
    }
}

pub fn tabular(style: &'static str, advances: &[(char, u16)]) -> Result<(), AssetFault> {
    let Some(first) = advances.first().copied() else {
        return Ok(());
    };
    match advances.iter().find(|(_, advance)| *advance != first.1) {
        Some(other) => Err(AssetFault::UnequalDigits {
            style,
            first,
            other: *other,
        }),
        None => Ok(()),
    }
}

pub fn face(
    font: &[u8],
    style: Style,
    characters: impl Iterator<Item = char>,
) -> Result<Face, AssetFault> {
    let mut font =
        FontRef::try_from_slice(font).map_err(|fault| AssetFault::Font(format!("{fault:?}")))?;
    if !font.set_variation(b"wght", f32::from(style.weight)) {
        return Err(AssetFault::Font("the font has no weight axis".to_owned()));
    }
    let units = font
        .units_per_em()
        .ok_or_else(|| AssetFault::Font("the font states no units per em".to_owned()))?;
    let scale = PxScale::from(f32::from(style.em_px) * font.height_unscaled() / units);
    let scaled = font.as_scaled(scale);
    let mut symbols = Vec::new();
    let mut digits = Vec::new();
    for character in characters {
        let id = font.glyph_id(character);
        if id.0 == 0 {
            return Err(AssetFault::MissingCharacter {
                style: style.name,
                character,
            });
        }
        let advance = (scaled.h_advance(id) * f32::from(ADVANCE_UNITS)).round() as u16;
        if character.is_ascii_digit() {
            digits.push((character, advance));
        }
        let outline = font.outline_glyph(id.with_scale_and_position(scale, point(0.0, 0.0)));
        symbols.push(outline.map_or_else(
            || Symbol {
                advance,
                width: 0,
                height: 0,
                left: 0,
                top: 0,
                coverage: Vec::new(),
            },
            |outline| {
                let bounds = outline.px_bounds();
                let (width, height) = (bounds.width() as usize, bounds.height() as usize);
                let mut coverage = vec![0; width * height];
                outline.draw(|x, y, value| {
                    if let Some(slot) = coverage.get_mut(y as usize * width + x as usize) {
                        *slot = level(value);
                    }
                });
                Symbol {
                    advance,
                    width: width as u16,
                    height: height as u16,
                    left: bounds.min.x as i16,
                    top: bounds.min.y as i16,
                    coverage,
                }
            },
        ));
    }
    tabular(style.name, &digits)?;
    Ok(Face {
        style,
        ascent: scaled.ascent().round() as i16,
        descent: (-scaled.descent()).round() as i16,
        symbols,
    })
}

pub fn icon(name: &str, svg: &str, size: u16) -> Result<Vec<u8>, AssetFault> {
    if !svg.contains(VIEW_BOX) {
        return Err(AssetFault::ViewBox {
            icon: name.to_owned(),
        });
    }
    let data = svg
        .split_once("<path")
        .and_then(|(_, rest)| rest.split_once(" d=\""))
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(data, _)| data)
        .ok_or_else(|| AssetFault::NoPath {
            icon: name.to_owned(),
        })?;
    let unreadable = |detail: &str| AssetFault::Path {
        icon: name.to_owned(),
        detail: detail.to_owned(),
    };
    let side = usize::from(size);
    let scale = f32::from(size) / VIEW_BOX_SIDE;
    let place = |x: f64, y: f64| point(x as f32 * scale, (y as f32 + VIEW_BOX_SIDE) * scale);
    let mut raster = Rasterizer::new(side, side);
    let mut contour: Option<(Point, Point)> = None;
    for segment in SimplifyingPathParser::from(data) {
        let segment = segment.map_err(|fault| unreadable(&fault.to_string()))?;
        if let SimplePathSegment::MoveTo { x, y } = segment {
            if let Some((first, last)) = contour {
                raster.draw_line(last, first);
            }
            contour = Some((place(x, y), place(x, y)));
            continue;
        }
        let (first, last) = contour.ok_or_else(|| unreadable("the path starts without a move"))?;
        let end = match segment {
            SimplePathSegment::MoveTo { .. } | SimplePathSegment::ClosePath => first,
            SimplePathSegment::LineTo { x, y }
            | SimplePathSegment::Quadratic { x, y, .. }
            | SimplePathSegment::CurveTo { x, y, .. } => place(x, y),
        };
        match segment {
            SimplePathSegment::MoveTo { .. } => {}
            SimplePathSegment::LineTo { .. } | SimplePathSegment::ClosePath => {
                raster.draw_line(last, end);
            }
            SimplePathSegment::Quadratic { x1, y1, .. } => {
                raster.draw_quad(last, place(x1, y1), end);
            }
            SimplePathSegment::CurveTo { x1, y1, x2, y2, .. } => {
                raster.draw_cubic(last, place(x1, y1), place(x2, y2), end);
            }
        }
        contour = Some((first, end));
    }
    let (first, last) = contour.ok_or_else(|| unreadable("the path draws nothing"))?;
    raster.draw_line(last, first);
    let mut coverage = vec![0; side * side];
    raster.for_each_pixel_2d(|x, y, value| {
        if let Some(slot) = coverage.get_mut(y as usize * side + x as usize) {
            *slot = level(value);
        }
    });
    Ok(coverage)
}

pub fn variant(name: &str) -> Result<String, AssetFault> {
    let word = |word: &str| {
        !word.is_empty()
            && word
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    if !name.starts_with(|first: char| first.is_ascii_lowercase()) || !name.split('_').all(word) {
        return Err(AssetFault::IconName {
            icon: name.to_owned(),
        });
    }
    Ok(name
        .split('_')
        .flat_map(|word| {
            let (first, rest) = word.split_at(1);
            [first.to_ascii_uppercase(), rest.to_owned()]
        })
        .collect())
}

pub fn drift(file: &str, generated: &[u8], committed: Option<&[u8]>) -> Result<(), AssetFault> {
    if committed == Some(generated) {
        Ok(())
    } else {
        Err(AssetFault::Drift {
            file: file.to_owned(),
        })
    }
}

pub fn text_table(faces: &[Face]) -> Result<Vec<u8>, AssetFault> {
    let layout = |detail: &str| AssetFault::Layout(detail.to_owned());
    let characters = faces
        .first()
        .ok_or_else(|| layout("no face"))?
        .symbols
        .len();
    if faces.iter().any(|face| face.symbols.len() != characters) {
        return Err(layout("the faces hold different characters"));
    }
    let counts = (u8::try_from(faces.len()), u8::try_from(characters));
    let (Ok(face_count), Ok(character_count)) = counts else {
        return Err(layout("a count exceeds one byte"));
    };
    let mut table = Vec::from(TEXT_MAGIC);
    table.extend([face_count, character_count]);
    let mut coverage: Vec<u8> = Vec::new();
    for face in faces {
        table.extend(face.style.em_px.to_le_bytes());
        table.extend(face.ascent.to_le_bytes());
        table.extend(face.descent.to_le_bytes());
        for symbol in &face.symbols {
            let offset = u32::try_from(coverage.len())
                .map_err(|_| layout("the coverage exceeds its offset field"))?;
            table.extend(symbol.advance.to_le_bytes());
            table.extend(symbol.width.to_le_bytes());
            table.extend(symbol.height.to_le_bytes());
            table.extend(symbol.left.to_le_bytes());
            table.extend(symbol.top.to_le_bytes());
            table.extend(offset.to_le_bytes());
            coverage.extend(&symbol.coverage);
        }
    }
    table.extend(coverage);
    Ok(table)
}

pub fn icon_table(sizes: &[u16], icons: &[(String, Vec<Vec<u8>>)]) -> Result<Vec<u8>, AssetFault> {
    if icons.is_empty() {
        return Err(AssetFault::Layout("no icon".to_owned()));
    }
    let counts = (u8::try_from(icons.len()), u8::try_from(sizes.len()));
    let (Ok(icon_count), Ok(size_count)) = counts else {
        return Err(AssetFault::Layout("a count exceeds one byte".to_owned()));
    };
    let mut table = Vec::from(ICON_MAGIC);
    table.extend([icon_count, size_count]);
    for size in sizes {
        table.extend(size.to_le_bytes());
    }
    for (name, coverages) in icons {
        if coverages.len() != sizes.len() {
            return Err(AssetFault::Layout(format!(
                "icon {name} covers {} of {} sizes",
                coverages.len(),
                sizes.len()
            )));
        }
        let length = u8::try_from(name.len())
            .map_err(|_| AssetFault::Layout(format!("icon name {name} exceeds one length byte")))?;
        table.push(length);
        table.extend(name.bytes());
    }
    for (index, size) in sizes.iter().enumerate() {
        for (name, coverages) in icons {
            let coverage = coverages.get(index).map_or(&[][..], Vec::as_slice);
            if coverage.len() != usize::from(*size) * usize::from(*size) {
                return Err(AssetFault::Layout(format!(
                    "icon {name} has {} bytes at side {size}",
                    coverage.len()
                )));
            }
            table.extend(coverage);
        }
    }
    Ok(table)
}
