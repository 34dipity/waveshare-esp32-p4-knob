use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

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
    Names { module: String, field: &'static str },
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
            Self::Names { module, field } => {
                write!(formatter, "{module} and its {field} record disagree")
            }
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

struct Module<'a> {
    functions: BTreeSet<&'a str>,
    callbacks: BTreeSet<&'a str>,
    interrupts: BTreeSet<&'a str>,
}

fn names<'a>(entry: &'a toml::Value, field: &str) -> Option<BTreeSet<&'a str>> {
    let array = entry.get(field)?.as_array()?;
    let items = array
        .iter()
        .map(toml::Value::as_str)
        .collect::<Option<BTreeSet<_>>>()?;
    (items.len() == array.len() && !items.iter().any(|item| item.trim().is_empty()))
        .then_some(items)
}

pub fn check(sources: &[(&str, &str)], record: &str) -> Result<Coverage, ForeignFault> {
    let table = record
        .parse::<toml::Table>()
        .map_err(|error| ForeignFault::Syntax(error.to_string()))?;
    let records = table
        .get("module")
        .and_then(toml::Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut recorded = BTreeMap::new();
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
        let functions = names(entry, "functions")
            .filter(|list| !list.is_empty())
            .ok_or_else(|| missing("functions"))?;
        let optional = |field| {
            if entry.get(field).is_some() {
                names(entry, field).ok_or_else(|| missing(field))
            } else {
                Ok(BTreeSet::new())
            }
        };
        let callbacks = optional("callbacks")?;
        let interrupts = optional("interrupts")?;
        if recorded
            .insert(
                path,
                Module {
                    functions,
                    callbacks,
                    interrupts,
                },
            )
            .is_some()
        {
            return Err(ForeignFault::Syntax(format!("duplicate module {path}")));
        }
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
            Ok((path, found))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut coverage = Coverage {
        modules: 0,
        functions: 0,
    };
    for (path, found) in &parsed {
        if found.first.is_none() {
            continue;
        }
        let module = (*path).to_owned();
        if found.declaration {
            return Err(ForeignFault::Syntax(format!(
                "use the registered bindings in {module}"
            )));
        }
        if !found.expected {
            return Err(ForeignFault::NoExpectation(module));
        }
        let Some(Module {
            functions,
            callbacks,
            interrupts,
        }) = recorded.get(path)
        else {
            return Err(ForeignFault::UnrecordedModule(module));
        };
        if !callbacks
            .iter()
            .copied()
            .eq(found.callbacks.iter().map(String::as_str))
        {
            return Err(ForeignFault::Names {
                module,
                field: "callbacks",
            });
        }
        if found.invalid_interrupt
            || !interrupts.is_subset(callbacks)
            || !interrupts
                .iter()
                .copied()
                .eq(found.interrupts.iter().map(String::as_str))
        {
            return Err(ForeignFault::Names {
                module,
                field: "interrupts",
            });
        }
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
    if let Some(path) = recorded.keys().copied().find(|path| {
        !parsed
            .iter()
            .any(|(source_path, found)| source_path == path && found.first.is_some())
    }) {
        return Err(ForeignFault::StaleModule(path.to_owned()));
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
    calls: BTreeSet<String>,
    callbacks: BTreeSet<String>,
    interrupts: BTreeSet<String>,
    invalid_interrupt: bool,
    declaration: bool,
    expected: bool,
}

fn hidden_binding(tree: &syn::UseTree, in_sys: bool) -> bool {
    use syn::UseTree;
    let module = |name: &syn::Ident| name == "sys" || name == "esp_idf_sys";
    match tree {
        UseTree::Path(path) => hidden_binding(&path.tree, in_sys || module(&path.ident)),
        UseTree::Group(group) => group.items.iter().any(|item| hidden_binding(item, in_sys)),
        UseTree::Glob(_) => in_sys,
        UseTree::Rename(rename) => in_sys || module(&rename.ident),
        UseTree::Name(name) => {
            in_sys
                && name.ident != "self"
                && name.ident != "esp"
                && !name.ident.to_string().starts_with(char::is_uppercase)
        }
    }
}

#[derive(Default)]
struct Imports {
    hidden: bool,
}

impl<'ast> syn::visit::Visit<'ast> for Imports {
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.hidden |= hidden_binding(&item.tree, false);
    }

    fn visit_item_extern_crate(&mut self, item: &'ast syn::ItemExternCrate) {
        self.hidden |= item.ident == "esp_idf_sys" && item.rename.is_some();
    }
}

impl Foreign {
    fn read(source: &str) -> Result<Self, ForeignFault> {
        use syn::visit::Visit;
        let mut imports = Imports::default();
        let tokens: proc_macro2::TokenStream = source
            .parse()
            .map_err(|error: proc_macro2::LexError| ForeignFault::Syntax(error.to_string()))?;
        let file = syn::parse2::<syn::File>(tokens.clone())
            .map_err(|error| ForeignFault::Syntax(error.to_string()))?;
        imports.visit_file(&file);
        if imports.hidden {
            return Err(ForeignFault::Syntax(
                "use sys:: paths for foreign functions".into(),
            ));
        }
        let mut found = Self {
            expected: expects_unsafe_code(&file),
            ..Default::default()
        };
        found.visit(tokens);
        Ok(found)
    }

    fn interrupt(&mut self, argument: &[proc_macro2::TokenTree]) {
        use proc_macro2::TokenTree::{Group, Ident};
        if let [Ident(some), Group(name), ..] = argument
            && some == "Some"
            && let [Ident(handler)] = name.stream().into_iter().collect::<Vec<_>>().as_slice()
        {
            self.interrupts.insert(handler.to_string());
        } else {
            self.invalid_interrupt = true;
        }
    }

    fn binding(name: &str) -> bool {
        !name.ends_with("_t")
            && !name.contains("_t__bindgen_")
            && !name
                .split_once("_t_")
                .is_some_and(|(_, value)| value.starts_with(char::is_uppercase))
            && !name.starts_with(char::is_uppercase)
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
            if name == "on_alarm"
                && let [Punct(colon), value @ ..] = next
                && colon.as_char() == ':'
            {
                self.first.get_or_insert(name.span().start().line);
                self.interrupt(value);
            }
            if name == "unsafe"
                || (name == "extern" && !matches!(next.first(),Some(Ident(what)) if what=="crate"))
            {
                self.first.get_or_insert(name.span().start().line);
            }
            if name == "extern" {
                let signature = match next {
                    [proc_macro2::TokenTree::Literal(_), signature @ ..] => signature,
                    _ => next,
                };
                match signature {
                    [Ident(keyword), Ident(handler), ..] if keyword == "fn" => {
                        self.callbacks.insert(handler.to_string());
                    }
                    [Group(body), ..] if body.delimiter() == Delimiter::Brace => {
                        self.declaration = true
                    }
                    _ => {}
                }
            }
            if (name == "sys" || name == "esp_idf_sys")
                && let [Punct(a), Punct(b), Ident(function), rest @ ..] = next
                && a.as_char() == ':'
                && b.as_char() == ':'
                && (matches!(rest, [Group(args), ..] if args.delimiter() == Delimiter::Parenthesis)
                    || Self::binding(&function.to_string()))
                && function != "link_patches"
            {
                self.first.get_or_insert(name.span().start().line);
                self.calls.insert(function.to_string());
                if function == "esp_intr_alloc" {
                    let [Group(args), ..] = rest else {
                        self.invalid_interrupt = true;
                        continue;
                    };
                    let items: Vec<_> = args.stream().into_iter().collect();
                    let handler = items
                        .split(|token| matches!(token,Punct(mark) if mark.as_char()==','))
                        .nth(2)
                        .unwrap_or_default();
                    self.interrupt(handler);
                }
            }
        }
    }
}

fn expects_unsafe_code(file: &syn::File) -> bool {
    file.attrs.iter().any(|attribute| {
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
