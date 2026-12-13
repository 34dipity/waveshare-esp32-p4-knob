use std::fmt;

const TABLES: [&str; 2] = ["disallowed-types", "disallowed-methods"];

#[derive(Debug, PartialEq, Eq)]
pub enum LintFault {
    Syntax(&'static str),
}

impl fmt::Display for LintFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(name) => write!(formatter, "the {name} lint configuration isn't TOML"),
        }
    }
}

pub fn missing(root: &str, firmware: &str) -> Result<Vec<String>, LintFault> {
    let root = root
        .parse::<toml::Table>()
        .map_err(|_| LintFault::Syntax("root"))?;
    let firmware = firmware
        .parse::<toml::Table>()
        .map_err(|_| LintFault::Syntax("firmware"))?;
    let mut absent = Vec::new();
    for table in TABLES {
        let kept = paths(&firmware, table);
        for path in paths(&root, table) {
            if !kept.contains(&path) {
                absent.push(format!("{table} {path}"));
            }
        }
    }
    Ok(absent)
}

fn paths<'a>(configuration: &'a toml::Table, table: &str) -> Vec<&'a str> {
    configuration
        .get(table)
        .and_then(toml::Value::as_array)
        .map(|rules| {
            rules
                .iter()
                .filter_map(|rule| {
                    rule.as_str()
                        .or_else(|| rule.get("path").and_then(toml::Value::as_str))
                })
                .collect()
        })
        .unwrap_or_default()
}
