const COLORS: [&str; 4] = ["#000", "#000000", "#fff", "#ffffff"];

const WORDS: [&str; 19] = [
    "black",
    "white",
    "currentcolor",
    "none",
    "solid",
    "dashed",
    "dotted",
    "double",
    "hidden",
    "inherit",
    "initial",
    "unset",
    "revert",
    "auto",
    "thin",
    "medium",
    "thick",
    "underline",
    "from-font",
];

const EFFECTS: [(&str, &str); 6] = [
    ("box-shadow", "none"),
    ("text-shadow", "none"),
    ("filter", "none"),
    ("backdrop-filter", "none"),
    ("mix-blend-mode", "normal"),
    ("background-blend-mode", "normal"),
];

#[must_use]
pub fn refused_sheet(sheet: &str) -> Vec<String> {
    uncommented(sheet)
        .split(['{', '}', ';'])
        .filter_map(|piece| {
            let (property, value) = piece.split_once(':')?;
            let (property, value) = (property.trim(), value.trim());
            refused(&property.to_ascii_lowercase(), &value.to_ascii_lowercase())
                .then(|| format!("{property}: {value}"))
        })
        .collect()
}

fn uncommented(sheet: &str) -> String {
    let mut kept = String::new();
    let mut rest = sheet;
    while let Some((before, after)) = rest.split_once("/*") {
        kept.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, later)| later);
    }
    kept.push_str(rest);
    kept
}

fn refused(property: &str, value: &str) -> bool {
    let value = value.trim_end_matches("!important").trim();
    if let Some((_, off)) = EFFECTS.iter().find(|(name, _)| *name == property) {
        return value != *off;
    }
    if property == "opacity" {
        return value != "1";
    }
    if value.contains("gradient(") {
        return true;
    }
    colored(property) && value.split([' ', ',']).any(foreign)
}

fn colored(property: &str) -> bool {
    ["color", "fill", "stroke"].contains(&property)
        || [
            "background",
            "border",
            "outline",
            "caret-color",
            "accent-color",
            "text-decoration",
            "column-rule",
            "text-emphasis",
        ]
        .iter()
        .any(|prefix| property.starts_with(prefix))
}

fn foreign(token: &str) -> bool {
    let token = token.trim();
    if token.is_empty() || token.starts_with(|first: char| first.is_ascii_digit() || first == '.') {
        return false;
    }
    if token.contains('(') {
        return true;
    }
    if token.starts_with('#') {
        return !COLORS.contains(&token);
    }
    !WORDS.contains(&token)
}

#[must_use]
pub fn refused_markup(markup: &str) -> Vec<String> {
    let mut refused = Vec::new();
    for name in ["style", "fill", "stroke"] {
        let opening = format!("{name}=\"");
        let mut rest = markup;
        while let Some(start) = rest.find(&opening) {
            let preceded = rest
                .get(..start)
                .and_then(|before| before.chars().next_back())
                .is_some_and(char::is_whitespace);
            let after = rest.get(start + opening.len()..).unwrap_or("");
            let value = after.split_once('"').map_or(after, |(value, _)| value);
            let painted = ["none", "currentcolor"].contains(&value.to_ascii_lowercase().as_str());
            if preceded && (name == "style" || !painted) {
                refused.push(format!("{name}=\"{value}\""));
            }
            rest = after;
        }
    }
    if markup.contains("<style") {
        refused.push("<style>".to_owned());
    }
    refused
}

#[must_use]
pub fn refused_script(script: &str) -> Vec<String> {
    script
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.contains(".style") || line.contains("cssText") || line.contains("'style'")
        })
        .map(str::to_owned)
        .collect()
}

#[must_use]
pub fn refused_code(markup: &str) -> Vec<String> {
    const GENERATED: &str = r#"<script type="module" src="/page.js"></script>"#;
    if !markup.contains(GENERATED) {
        return vec!["missing generated module".to_owned()];
    }
    let rest = markup.replacen(GENERATED, "", 1).to_ascii_lowercase();
    let mut refused = Vec::new();
    for element in rest.split('<').skip(1) {
        let tag = element.split_once('>').map_or(element, |(tag, _)| tag);
        let event = tag
            .split('=')
            .take(tag.matches('=').count())
            .filter_map(|part| {
                part.rsplit(|c: char| c.is_whitespace() || c == '/')
                    .find(|s| !s.is_empty())
            })
            .any(|name| name.starts_with("on"));
        if tag.starts_with("script") || tag.contains("javascript:") || event {
            refused.push(tag.to_owned());
        }
    }
    refused
}
