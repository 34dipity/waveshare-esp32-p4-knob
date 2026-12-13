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
                "{file}:{line} uses foreign code outside {FOREIGN_DIRECTORY}"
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
    let parsed = sources
        .iter()
        .map(|&(path, source)| {
            let found = Foreign::read(source)?;
            if let Some(line) = found.first
                && !path.starts_with(FOREIGN_DIRECTORY)
            {
                return Err(ForeignFault::Outside {
                    file: path.to_owned(),
                    line,
                });
            }
            Ok((path, source, found))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut coverage = Coverage {
        modules: 0,
        functions: 0,
    };
    for (path, source, found) in &parsed {
        if found.first.is_none() {
            continue;
        }
        let module = (*path).to_owned();
        if !expects_unsafe_code(source) {
            return Err(ForeignFault::NoExpectation(module));
        }
        let Some((_, functions)) = recorded.iter().find(|(recorded, _)| recorded == path) else {
            return Err(ForeignFault::UnrecordedModule(module));
        };
        let called = &found.calls;
        if let Some(function) = called
            .iter()
            .find(|call| !functions.contains(&call.as_str()))
        {
            return Err(ForeignFault::UnrecordedCall {
                module,
                function: (*function).to_owned(),
            });
        }
        if let Some(function) = functions
            .iter()
            .find(|function| !called.contains(**function))
        {
            return Err(ForeignFault::StaleCall {
                module,
                function: (*function).to_owned(),
            });
        }
        coverage.modules += 1;
        coverage.functions += functions.len();
    }
    if let Some((path, _)) = recorded.iter().find(|(path, _)| {
        !parsed
            .iter()
            .any(|(source_path, _, found)| source_path == path && found.first.is_some())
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

#[derive(Default)]
struct Foreign {
    first: Option<usize>,
    calls: std::collections::BTreeSet<String>,
}

impl Foreign {
    fn read(source: &str) -> Result<Self, ForeignFault> {
        let mut found = Self::default();
        found.visit(
            source
                .parse()
                .map_err(|error: proc_macro2::LexError| ForeignFault::Syntax(error.to_string()))?,
        );
        Ok(found)
    }

    fn visit(&mut self, stream: proc_macro2::TokenStream) {
        use proc_macro2::{
            Delimiter,
            TokenTree::{Group, Ident, Punct},
        };
        let tokens: Vec<_> = stream.into_iter().collect();
        for (offset, token) in tokens.iter().enumerate() {
            if let Group(group) = token {
                self.visit(group.stream());
                continue;
            }
            let Ident(name) = token else {
                continue;
            };
            let next = &tokens[offset + 1..];
            if name == "unsafe"
                || (name == "extern" && !matches!(next.first(),Some(Ident(what)) if what=="crate"))
            {
                self.first.get_or_insert(name.span().start().line);
            }
            if (name == "sys" || name == "esp_idf_sys")
                && let [Punct(a), Punct(b), Ident(function), Group(args), ..] = next
                && a.as_char() == ':'
                && b.as_char() == ':'
                && args.delimiter() == Delimiter::Parenthesis
                && function != "link_patches"
            {
                self.first.get_or_insert(name.span().start().line);
                self.calls.insert(function.to_string());
            }
        }
    }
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
