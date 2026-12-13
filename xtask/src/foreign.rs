use std::fmt;

pub const FOREIGN_DIRECTORY: &str = "firmware/src/ffi/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    pub modules: usize,
    pub functions: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForeignFault {
    Syntax(String),
    MissingField { module: String, field: &'static str },
    Outside { file: String, line: usize },
    NoExpectation(String),
    UnrecordedModule(String),
    StaleModule(String),
    UnrecordedCall { module: String, function: String },
    StaleCall { module: String, function: String },
}

impl fmt::Display for ForeignFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(formatter, "unreadable record: {error}"),
            Self::MissingField { module, field } => {
                write!(formatter, "the record of {module} lacks {field}")
            }
            Self::Outside { file, line } => write!(
                formatter,
                "{file}:{line} uses unsafe outside {FOREIGN_DIRECTORY}"
            ),
            Self::NoExpectation(module) => write!(
                formatter,
                "{module} lacks the unsafe_code expectation with its reason"
            ),
            Self::UnrecordedModule(module) => {
                write!(formatter, "{module} uses unsafe without a record")
            }
            Self::StaleModule(module) => {
                write!(
                    formatter,
                    "the record names {module}, which holds no unsafe"
                )
            }
            Self::UnrecordedCall { module, function } => write!(
                formatter,
                "{module} calls {function}, which its record lacks"
            ),
            Self::StaleCall { module, function } => write!(
                formatter,
                "the record of {module} names {function}, which the module no longer calls"
            ),
        }
    }
}

impl std::error::Error for ForeignFault {}

pub fn check(sources: &[(&str, &str)], record: &str) -> Result<Coverage, ForeignFault> {
    let table = record
        .parse::<toml::Table>()
        .map_err(|error| ForeignFault::Syntax(error.to_string()))?;
    let records = table
        .get("module")
        .and_then(toml::Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut recorded: Vec<(&str, Vec<&str>)> = Vec::new();
    for (index, entry) in records.iter().enumerate() {
        let path = text(entry, "path").ok_or_else(|| ForeignFault::MissingField {
            module: format!("record {}", index + 1),
            field: "path",
        })?;
        let missing = |field| ForeignFault::MissingField {
            module: path.to_owned(),
            field,
        };
        text(entry, "reason").ok_or_else(|| missing("reason"))?;
        let functions: Vec<&str> = entry
            .get("functions")
            .and_then(toml::Value::as_array)
            .map(|functions| functions.iter().filter_map(toml::Value::as_str).collect())
            .filter(|functions: &Vec<&str>| !functions.is_empty())
            .ok_or_else(|| missing("functions"))?;
        recorded.push((path, functions));
    }
    for (path, source) in sources {
        if path.starts_with(FOREIGN_DIRECTORY) {
            continue;
        }
        if let Some(line) = unsafe_lines(source).first() {
            return Err(ForeignFault::Outside {
                file: (*path).to_owned(),
                line: *line,
            });
        }
    }
    let mut coverage = Coverage {
        modules: 0,
        functions: 0,
    };
    for (path, source) in sources {
        if !path.starts_with(FOREIGN_DIRECTORY) || unsafe_lines(source).is_empty() {
            continue;
        }
        let module = (*path).to_owned();
        if !expects_unsafe_code(source) {
            return Err(ForeignFault::NoExpectation(module));
        }
        let Some((_, functions)) = recorded.iter().find(|(recorded, _)| recorded == path) else {
            return Err(ForeignFault::UnrecordedModule(module));
        };
        let called = calls(source);
        if let Some(function) = called.iter().find(|call| !functions.contains(call)) {
            return Err(ForeignFault::UnrecordedCall {
                module,
                function: (*function).to_owned(),
            });
        }
        if let Some(function) = functions.iter().find(|function| !called.contains(function)) {
            return Err(ForeignFault::StaleCall {
                module,
                function: (*function).to_owned(),
            });
        }
        coverage.modules += 1;
        coverage.functions += functions.len();
    }
    if let Some((path, _)) = recorded.iter().find(|(path, _)| {
        !sources
            .iter()
            .any(|(source_path, source)| source_path == path && !unsafe_lines(source).is_empty())
    }) {
        return Err(ForeignFault::StaleModule((*path).to_owned()));
    }
    Ok(coverage)
}

fn text<'a>(entry: &'a toml::Value, field: &str) -> Option<&'a str> {
    entry
        .get(field)
        .and_then(toml::Value::as_str)
        .filter(|value| !value.is_empty())
}

fn is_name(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn code(line: &str) -> &str {
    line.find("//").map_or(line, |comment| &line[..comment])
}

fn unsafe_lines(source: &str) -> Vec<usize> {
    const KEYWORD: &str = "unsafe";
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            let code = code(line);
            let mut quoted = false;
            let mut previous = ' ';
            code.char_indices().any(|(at, character)| {
                if character == '"' && previous != '\\' {
                    quoted = !quoted;
                }
                previous = character;
                !quoted
                    && code[at..].starts_with(KEYWORD)
                    && !code[..at].ends_with(is_name)
                    && !code[at + KEYWORD.len()..].starts_with(is_name)
            })
        })
        .map(|(index, _)| index + 1)
        .collect()
}

fn expects_unsafe_code(source: &str) -> bool {
    let Ok(file) = syn::parse_file(source) else {
        return false;
    };
    file.attrs.into_iter().any(|attribute| {
        if !attribute.path().is_ident("expect") {
            return false;
        }
        let mut found = false;
        let mut explained = false;
        let parsed = attribute.parse_nested_meta(|item| {
            if item.path.is_ident("unsafe_code") {
                found = true;
            } else if item.path.is_ident("reason") {
                let reason: syn::LitStr = item.value()?.parse()?;
                explained = !reason.value().trim().is_empty();
            }
            Ok(())
        });
        parsed.is_ok() && found && explained
    })
}

fn calls(source: &str) -> Vec<&str> {
    const PREFIX: &str = "sys::";
    let mut called = Vec::new();
    for line in source.lines().map(code) {
        let mut rest = line;
        while let Some(found) = rest.find(PREFIX) {
            let after = &rest[found + PREFIX.len()..];
            let name_end = after
                .find(|character| !is_name(character))
                .unwrap_or(after.len());
            let name = &after[..name_end];
            if !name.is_empty() && after[name_end..].starts_with('(') && !called.contains(&name) {
                called.push(name);
            }
            rest = after;
        }
    }
    called
}
