use ocomment_core::{CommentKind, Language, ScanOptions, detect_language, scan};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::path::Path;
use syn::ext::IdentExt;

#[derive(Default)]
struct Markers {
    documents: Vec<(usize, String)>,
    operations: Vec<usize>,
}

impl Markers {
    fn attribute(&mut self, tokens: &[TokenTree]) {
        match tokens {
            [TokenTree::Ident(name), TokenTree::Punct(equal), value @ ..]
                if name.unraw() == "doc" && equal.as_char() == '=' =>
            {
                let value: TokenStream = value.iter().cloned().collect();
                self.documents
                    .push((name.span().start().line, value.to_string()));
            }
            [TokenTree::Ident(name), TokenTree::Group(options)] if name.unraw() == "cfg_attr" => {
                let args: Vec<_> = options.stream().into_iter().collect();
                let comma = |t: &TokenTree| matches!(t, TokenTree::Punct(p) if p.as_char() == ',');
                for item in args.split(comma).skip(1) {
                    self.attribute(item);
                }
            }
            _ => {}
        }
    }

    fn visit(&mut self, stream: TokenStream) {
        let mut tokens = stream.into_iter().peekable();
        while let Some(token) = tokens.next() {
            match token {
                TokenTree::Ident(name) if name == "unsafe" => {
                    let block = matches!(tokens.peek(), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace);
                    let implementation =
                        matches!(tokens.peek(), Some(TokenTree::Ident(next)) if next == "impl");
                    if block || implementation {
                        self.operations.push(name.span().start().line);
                    }
                }
                TokenTree::Punct(hash) if hash.as_char() == '#' => {
                    if matches!(tokens.peek(), Some(TokenTree::Punct(p)) if p.as_char() == '!') {
                        tokens.next();
                    }
                    if let Some(TokenTree::Group(group)) = tokens.peek()
                        && group.delimiter() == Delimiter::Bracket
                    {
                        self.attribute(&group.stream().into_iter().collect::<Vec<_>>());
                    }
                }
                TokenTree::Group(group) => self.visit(group.stream()),
                TokenTree::Ident(_) | TokenTree::Literal(_) | TokenTree::Punct(_) => {}
            }
        }
    }
}

pub fn language(name: &str) -> Option<Language> {
    if name
        .strip_prefix("vendor/")
        .is_some_and(|path| path.contains('/') && !path.ends_with("/UPSTREAM.toml"))
        || name.starts_with(".agents/skills/waveshare-esp32-p4-knob/references/upstream/")
    {
        return None;
    }
    let path = Path::new(name);
    let file = path.file_name()?.to_str()?;
    if file.ends_with(".json") {
        return Some(Language::Jsonc);
    }
    if file == "Cargo.lock" {
        return Some(Language::Toml);
    }
    if file.ends_with(".events")
        || file.starts_with("sdkconfig.defaults")
        || file.starts_with("partitions") && file.ends_with(".csv")
        || matches!(
            file,
            "justfile"
                | ".gitignore"
                | ".gitattributes"
                | "CMakeLists.txt"
                | "Kconfig"
                | "Kconfig.projbuild"
        )
    {
        return Some(Language::Shell);
    }
    detect_language(Some(path), &[]).map(|d| d.language)
}

fn notice(raw: &str) -> bool {
    let mut found = false;
    for line in raw.lines() {
        let item = line
            .trim()
            .trim_start_matches("/*")
            .trim_start_matches("//")
            .trim_start_matches('#')
            .trim_end_matches("*/")
            .trim_start_matches('*')
            .trim();
        if item.is_empty() {
            continue;
        }
        if let Some(id) = item.strip_prefix("SPDX-License-Identifier: ") {
            let mut operand = true;
            for field in id.split_ascii_whitespace() {
                if operand {
                    if !field
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b".-+()".contains(&byte))
                    {
                        return false;
                    }
                } else if !matches!(field, "OR" | "AND" | "WITH") {
                    return false;
                }
                operand = !operand;
            }
            if operand {
                return false;
            }
        } else if let Some(value) = item
            .strip_prefix("SPDX-FileCopyrightText: ")
            .or_else(|| item.strip_prefix("Copyright "))
        {
            let Some((year, author)) = value.trim_start_matches("(c) ").split_once(' ') else {
                return false;
            };
            if year.len() != 4
                || !year.bytes().all(|b| b.is_ascii_digit())
                || author.trim().is_empty()
            {
                return false;
            }
        } else {
            return false;
        }
        found = true;
    }
    found
}

fn interpreter(name: &str, token: &str) -> bool {
    let Some(path) = token
        .strip_prefix("#!")
        .and_then(|line| line.split_whitespace().next())
    else {
        return false;
    };
    path.starts_with('/')
        && matches!(
            Path::new(name).extension().and_then(|ext| ext.to_str()),
            Some("sh" | "bash" | "zsh" | "py" | "rb" | "js" | "mjs" | "ts")
        )
}

fn line_at(source: &str, start: usize) -> usize {
    source.as_bytes()[..start]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

pub fn violation(name: &str, source: &str) -> Option<usize> {
    let language = language(name)?;
    const GUARD_NOTICE: &str = "/*\n * SPDX-FileCopyrightText: 2026 Waveshare\n * SPDX-License-Identifier: Apache-2.0\n */";
    if name == "firmware/src/ffi/guard.rs" && !source.starts_with(GUARD_NOTICE) {
        return Some(1);
    }
    if name.ends_with(".events") {
        return source
            .lines()
            .position(|line| line.trim_start().starts_with('#'))
            .map(|index| index + 1);
    }
    let adapter = name.starts_with("firmware/src/ffi/") && name.ends_with(".rs");
    let mut markers = Markers::default();
    if language == Language::Rust
        && (adapter || source.contains("doc") || source.contains("SAFETY:"))
    {
        let Ok(stream) = source.parse::<TokenStream>() else {
            return Some(1);
        };
        markers.visit(stream);
        if let Some((line, _)) = markers.documents.first() {
            return Some(*line);
        }
    }
    let report = scan(source.as_bytes(), language, ScanOptions::default());
    if !report.valid {
        return Some(1);
    }
    for comment in report.comments {
        let range = comment.span.start..comment.span.end;
        let token = &source[range.clone()];
        let line = line_at(source, range.start);
        if Path::new(name)
            .file_name()
            .is_some_and(|file| file == "Cargo.lock")
            && matches!(
                (line, token),
                (1, "# This file is automatically @generated by Cargo.")
                    | (2, "# It is not intended for manual editing.")
            )
        {
            continue;
        }
        if (comment.kind == CommentKind::License && notice(token))
            || (comment.kind == CommentKind::Shebang && interpreter(name, token))
        {
            continue;
        }
        if adapter
            && source[..range.start]
                .rsplit('\n')
                .next()
                .is_some_and(|line| line.trim().is_empty())
            && token
                .strip_prefix("// SAFETY: ")
                .is_some_and(|body| !body.trim().is_empty())
            && let Some(index) = markers.operations.iter().position(|at| *at == line + 1)
        {
            markers.operations.remove(index);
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
        return Some(line);
    }
    if adapter {
        markers.operations.first().copied()
    } else {
        None
    }
}

fn patch_comments(language: Language, source: &str) -> Option<Vec<(usize, String)>> {
    let report = scan(source.as_bytes(), language, ScanOptions::default());
    if !report.valid {
        return None;
    }
    let mut items = Vec::new();
    for comment in report.comments {
        let token = &source[comment.span.start..comment.span.end];
        if comment.kind == CommentKind::License && notice(token) {
            continue;
        }
        items.push((line_at(source, comment.span.start), token.to_owned()));
    }
    if language == Language::Rust {
        let mut markers = Markers::default();
        markers.visit(source.parse().ok()?);
        items.extend(markers.documents);
        items.sort_by_key(|(line, _)| *line);
    }
    Some(items)
}

pub fn patch_violation(name: &str, original: &str, changed: &str) -> Option<usize> {
    let language = language(name)?;
    let (Some(saved), Some(local)) = (
        patch_comments(language, original),
        patch_comments(language, changed),
    ) else {
        return Some(1);
    };
    let mut saved = saved.into_iter();
    for (line, token) in local {
        if !saved.any(|(_, item)| item == token) {
            return Some(line);
        }
    }
    None
}
