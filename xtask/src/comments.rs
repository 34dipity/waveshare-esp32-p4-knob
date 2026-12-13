use ocomment_core::{CommentKind, Language, ScanOptions, detect_language, scan};
use std::path::Path;

pub fn language(name: &str) -> Option<Language> {
    if name.starts_with("vendor/")
        || name.starts_with(".agents/skills/waveshare-esp32-p4-knob/references/upstream/")
        || name.ends_with("Cargo.lock")
        || name.starts_with("verification/receipts/")
    {
        return None;
    }
    let path = Path::new(name);
    let file = path.file_name()?.to_str()?;
    if file.starts_with("sdkconfig.defaults")
        || file.starts_with("partitions") && file.ends_with(".csv")
        || matches!(
            file,
            "justfile" | ".gitignore" | ".gitattributes" | "CMakeLists.txt"
        )
    {
        return Some(Language::Shell);
    }
    detect_language(Some(path), &[]).map(|d| d.language)
}

pub fn violation(name: &str, source: &str) -> Option<usize> {
    let report = scan(source.as_bytes(), language(name)?, ScanOptions::default());
    if !report.valid {
        return Some(1);
    }
    for comment in report.comments {
        let range = comment.span.start..comment.span.end;
        let token = &source[range.clone()];
        if matches!(
            comment.kind,
            CommentKind::License | CommentKind::Shebang | CommentKind::Encoding
        ) {
            continue;
        }
        if name.starts_with("firmware/src/ffi/")
            && name.ends_with(".rs")
            && token
                .strip_prefix("// SAFETY: ")
                .is_some_and(|body| !body.trim().is_empty())
            && source[range.end..].lines().nth(1).is_some_and(|line| {
                line.split(|c: char| !c.is_alphanumeric() && c != '_')
                    .any(|part| part == "unsafe")
            })
        {
            continue;
        }
        if name.starts_with("firmware/sdkconfig.defaults")
            && token
                .strip_prefix("# CONFIG_")
                .and_then(|name| name.strip_suffix(" is not set"))
                .is_some_and(|key| {
                    !key.is_empty()
                        && key
                            .bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                })
        {
            continue;
        }
        return Some(
            source.as_bytes()[..range.start]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1,
        );
    }
    None
}
