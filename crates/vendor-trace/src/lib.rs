use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceFault {
    NoSection,
    LineOutsideSection(usize),
    RepeatedSection(String),
    EmptySection(String),
    MissingSection(String),
    UnexpectedSection(String),
    Absent(String),
    Drift { name: String, line: usize },
}

impl fmt::Display for TraceFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSection => formatter.write_str("the trace holds no section"),
            Self::LineOutsideSection(line) => {
                write!(formatter, "line {line} stands before the first section")
            }
            Self::RepeatedSection(name) => write!(formatter, "section [{name}] appears twice"),
            Self::EmptySection(name) => write!(formatter, "section [{name}] holds no line"),
            Self::MissingSection(name) => write!(formatter, "the trace lacks section [{name}]"),
            Self::UnexpectedSection(name) => {
                write!(formatter, "the trace holds section [{name}] out of place")
            }
            Self::Absent(name) => write!(formatter, "no committed trace exists as {name}"),
            Self::Drift { name, line } => write!(
                formatter,
                "the committed trace {name} differs from the generated one at line {line}"
            ),
        }
    }
}

impl std::error::Error for TraceFault {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<'a> {
    pub name: &'a str,
    pub lines: Vec<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trace<'a> {
    sections: Vec<Section<'a>>,
}

impl<'a> Trace<'a> {
    pub fn parse(text: &'a str) -> Result<Self, TraceFault> {
        let mut sections: Vec<Section<'a>> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim_end();
            if line.is_empty() {
                continue;
            }
            let name = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'));
            match (name, sections.last_mut()) {
                (Some(name), last) => {
                    if let Some(empty) = last.filter(|section| section.lines.is_empty()) {
                        return Err(TraceFault::EmptySection(empty.name.to_owned()));
                    }
                    if sections.iter().any(|section| section.name == name) {
                        return Err(TraceFault::RepeatedSection(name.to_owned()));
                    }
                    sections.push(Section {
                        name,
                        lines: Vec::new(),
                    });
                }
                (None, Some(section)) => section.lines.push(line),
                (None, None) => return Err(TraceFault::LineOutsideSection(index + 1)),
            }
        }
        match sections.last() {
            None => Err(TraceFault::NoSection),
            Some(last) if last.lines.is_empty() => {
                Err(TraceFault::EmptySection(last.name.to_owned()))
            }
            Some(_) => Ok(Self { sections }),
        }
    }

    #[must_use]
    pub fn sections(&self) -> &[Section<'a>] {
        &self.sections
    }

    pub fn section(&self, name: &str) -> Result<&[&'a str], TraceFault> {
        self.sections
            .iter()
            .find(|section| section.name == name)
            .map(|section| section.lines.as_slice())
            .ok_or_else(|| TraceFault::MissingSection(name.to_owned()))
    }

    pub fn require(&self, names: &[&str]) -> Result<(), TraceFault> {
        for (index, expected) in names.iter().enumerate() {
            match self.sections.get(index) {
                Some(found) if found.name == *expected => {}
                Some(found) if self.section(expected).is_ok() => {
                    return Err(TraceFault::UnexpectedSection(found.name.to_owned()));
                }
                Some(_) | None => return Err(TraceFault::MissingSection((*expected).to_owned())),
            }
        }
        match self.sections.get(names.len()) {
            Some(surplus) => Err(TraceFault::UnexpectedSection(surplus.name.to_owned())),
            None => Ok(()),
        }
    }
}

pub const PANEL_SECTIONS: [&str; 8] = [
    "create",
    "reset",
    "start",
    "start with a failed identity read",
    "start with a failed write",
    "brightness",
    "display on the serial transport",
    "display switch of the driver on the display link",
];

pub const CONTROLLER_SECTIONS: [&str; 12] = [
    "channel",
    "start with a silent bus",
    "start",
    "report with a contact",
    "report with a wrong acknowledge byte after a contact",
    "report with a release",
    "report after one failed write",
    "report after one failed read",
    "report with a silent bus",
    "report with failed reads",
    "decode",
    "stop",
];

pub const CODEC_SECTIONS: [&str; 9] = [
    "channel",
    "open over clear registers",
    "format over clear registers",
    "start over clear registers",
    "stop over clear registers",
    "open over set registers",
    "format over set registers",
    "start over set registers",
    "stop over set registers",
];

pub fn compare(name: &str, generated: &str, committed: Option<&str>) -> Result<(), TraceFault> {
    let committed = committed.ok_or_else(|| TraceFault::Absent(name.to_owned()))?;
    if generated == committed {
        return Ok(());
    }
    let mut generated = generated.split_inclusive('\n');
    let mut committed = committed.split_inclusive('\n');
    let mut line = 1;
    while let (Some(ours), Some(theirs)) = (generated.next(), committed.next()) {
        if ours != theirs {
            break;
        }
        line += 1;
    }
    Err(TraceFault::Drift {
        name: name.to_owned(),
        line,
    })
}
