//! The settings of a template: the named arguments of the function a document
//! is shown with, read from the package that defines it and written back into
//! the call.

use std::ops::Range;
use std::path::Path;
use std::str::FromStr;

use serde::Serialize;
use typst_syntax::ast::{self, AstNode};
use typst_syntax::package::PackageSpec;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, EditError};
use crate::packages::{self, Packages};
use crate::picture::quoted;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    Text,
    Number,
    Bool,
    Date,
    /// Entries of a dictionary.
    Group,
    /// Anything else, changed in Source view.
    Code,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Setting {
    pub key: String,
    pub kind: SettingKind,
    /// What the document sets: text as itself, a date as 2026-12-24, and code
    /// as written.
    pub value: Option<String>,
    /// The template's own value, as written there.
    pub default: String,
    pub help: String,
    /// Only for a group.
    pub entries: Vec<Setting>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    /// The template function.
    pub name: String,
    pub settings: Vec<Setting>,
}

/// The call that shows the document with a template.
struct Call<'a> {
    name: String,
    package: String,
    args: LinkedNode<'a>,
}

/// A parameter of the template function.
struct Param {
    key: String,
    default: String,
    help: String,
    types: String,
}

fn call<'a>(root: &LinkedNode<'a>) -> Option<Call<'a>> {
    // The names imported from packages.
    let mut imports = Vec::new();
    for node in root.get().children() {
        if let Some(import) = node.cast::<ast::ModuleImport>()
            && let ast::Expr::Str(path) = import.source()
            && path.get().starts_with('@')
        {
            imports.push((path.get().to_string(), import.imports()));
        }
    }
    let package_of = |name: &str| {
        imports.iter().find_map(|(path, names)| match names {
            Some(ast::Imports::Wildcard) => Some(path.clone()),
            Some(ast::Imports::Items(items)) => items
                .iter()
                .any(|item| item.bound_name().as_str() == name)
                .then(|| path.clone()),
            None => None,
        })
    };
    root.children()
        .filter(|n| n.kind() == SyntaxKind::ShowRule)
        .find_map(|rule| {
            let transform = rule.children().next_back()?;
            let found = match transform.kind() {
                // `#show: name.with(..)`
                SyntaxKind::FuncCall => {
                    let access = transform.children().next()?;
                    let parts = access.get().cast::<ast::FieldAccess>()?;
                    let ast::Expr::Ident(name) = parts.target() else {
                        return None;
                    };
                    (parts.field().as_str() == "with").then_some(())?;
                    (name.to_string(), transform.clone())
                }
                // `#show: it => name(.., it)`
                SyntaxKind::Closure => {
                    let body = transform.children().next_back()?;
                    let callee = body.get().cast::<ast::FuncCall>()?.callee();
                    let ast::Expr::Ident(name) = callee else {
                        return None;
                    };
                    (name.to_string(), body.clone())
                }
                _ => return None,
            };
            let (name, called) = found;
            let args = called.children().find(|c| c.kind() == SyntaxKind::Args)?;
            Some(Call {
                package: package_of(&name)?,
                name,
                args,
            })
        })
}

/// The `///` comment lines above `node`, and the types its `->` line names.
fn documented(node: &LinkedNode) -> (String, String) {
    let mut lines = Vec::new();
    let mut before = node.prev_sibling_with_trivia();
    while let Some(found) = before {
        match found.kind() {
            SyntaxKind::Space | SyntaxKind::Comma => {}
            SyntaxKind::LineComment => match found.get().leaf_text().strip_prefix("///") {
                Some(text) => lines.push(text.trim().to_owned()),
                None => break,
            },
            _ => break,
        }
        before = found.prev_sibling_with_trivia();
    }
    lines.reverse();
    let types = lines
        .iter()
        .find_map(|l| l.strip_prefix("->"))
        .unwrap_or_default();
    let help: Vec<&str> = lines
        .iter()
        .take_while(|l| !l.is_empty() && !l.starts_with("->"))
        .map(String::as_str)
        .collect();
    (help.join(" "), types.trim().to_owned())
}

fn params(closure: &LinkedNode) -> Option<Vec<Param>> {
    let params = closure
        .children()
        .find(|c| c.kind() == SyntaxKind::Params)?;
    Some(
        params
            .children()
            .filter_map(|node| {
                let named = node.cast::<ast::Named>()?;
                let (help, types) = documented(&node);
                Some(Param {
                    key: named.name().to_string(),
                    default: named.expr().to_untyped().full_text().to_string(),
                    help,
                    types,
                })
            })
            .collect(),
    )
}

/// The parameters of `name`, defined in `file` or in a file it imports.
fn definition(folder: &Path, file: &Path, name: &str, depth: u8) -> Option<Vec<Param>> {
    let text = std::fs::read_to_string(file).ok()?;
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    for node in root.children() {
        if let Some(binding) = node.cast::<ast::LetBinding>()
            && matches!(binding.kind(), ast::LetBindingKind::Closure(found) if found.as_str() == name)
        {
            return params(&node.children().find(|c| c.kind() == SyntaxKind::Closure)?);
        }
    }
    let depth = depth.checked_sub(1)?;
    for node in root.children() {
        let Some(import) = node.cast::<ast::ModuleImport>() else {
            continue;
        };
        let ast::Expr::Str(path) = import.source() else {
            continue;
        };
        let original = match import.imports() {
            Some(ast::Imports::Wildcard) => name.to_owned(),
            Some(ast::Imports::Items(items)) => {
                let Some(item) = items.iter().find(|i| i.bound_name().as_str() == name) else {
                    continue;
                };
                item.original_name().to_string()
            }
            None => continue,
        };
        if let Some(next) = packages::joined(folder, file, &path.get())
            && let Some(found) = definition(folder, &next, &original, depth)
        {
            return Some(found);
        }
    }
    None
}

/// `datetime(year: 2026, month: 12, day: 24)` as 2026-12-24.
fn date(expr: ast::Expr) -> Option<String> {
    let ast::Expr::FuncCall(call) = expr else {
        return None;
    };
    let ast::Expr::Ident(name) = call.callee() else {
        return None;
    };
    (name.as_str() == "datetime").then_some(())?;
    let mut parts = [None; 3];
    for arg in call.args().items() {
        let ast::Arg::Named(named) = arg else {
            return None;
        };
        let at = ["year", "month", "day"]
            .iter()
            .position(|k| *k == named.name().as_str())?;
        let ast::Expr::Int(number) = named.expr() else {
            return None;
        };
        parts[at] = Some(number.get());
    }
    let [year, month, day] = parts;
    Some(format!("{:04}-{:02}-{:02}", year?, month?, day?))
}

/// Content holding nothing but words.
fn words(block: ast::ContentBlock) -> Option<String> {
    let mut out = String::new();
    for expr in block.body().exprs() {
        match expr {
            ast::Expr::Text(text) => out.push_str(text.get()),
            ast::Expr::Space(_) => out.push(' '),
            _ => return None,
        }
    }
    Some(out.trim().to_owned())
}

/// How a written value is edited, and what it holds.
pub(crate) fn written(expr: ast::Expr) -> (SettingKind, String) {
    let code = || expr.to_untyped().full_text().to_string();
    match expr {
        ast::Expr::Str(s) => (SettingKind::Text, s.get().to_string()),
        ast::Expr::Bool(b) => (SettingKind::Bool, b.get().to_string()),
        ast::Expr::Int(_) | ast::Expr::Float(_) | ast::Expr::Numeric(_) => {
            (SettingKind::Number, code())
        }
        ast::Expr::ContentBlock(block) => match words(block) {
            Some(text) => (SettingKind::Text, text),
            None => (SettingKind::Code, code()),
        },
        ast::Expr::Dict(_) => (SettingKind::Group, String::new()),
        _ => match date(expr) {
            Some(day) => (SettingKind::Date, day),
            None => (SettingKind::Code, code()),
        },
    }
}

/// How an unwritten setting is edited, from the template's default.
fn unwritten(param: &Param) -> SettingKind {
    let source = Source::detached(format!("#({})", param.default));
    let root = LinkedNode::new(source.root());
    let expr = root
        .children()
        .find_map(|n| n.get().cast::<ast::Parenthesized>().map(|p| p.expr()));
    let types = &param.types;
    let takes_text = types.is_empty()
        || ["str", "string", "content"]
            .iter()
            .any(|t| types.split('|').any(|p| p.trim() == *t));
    match expr {
        Some(ast::Expr::None(_) | ast::Expr::Auto(_)) if takes_text => SettingKind::Text,
        Some(ast::Expr::None(_) | ast::Expr::Auto(_)) if types.contains("datetime") => {
            SettingKind::Date
        }
        Some(ast::Expr::Str(_)) => SettingKind::Text,
        Some(ast::Expr::Bool(_)) => SettingKind::Bool,
        Some(ast::Expr::Int(_) | ast::Expr::Float(_) | ast::Expr::Numeric(_)) => {
            SettingKind::Number
        }
        _ if types.starts_with("datetime") => SettingKind::Date,
        _ => SettingKind::Code,
    }
}

/// The entries of a written dictionary that can be typed into.
fn entries(dict: ast::Dict) -> Vec<Setting> {
    dict.items()
        .filter_map(|item| {
            let (key, value) = match item {
                ast::DictItem::Named(n) => (n.name().to_string(), n.expr()),
                ast::DictItem::Keyed(k) => match k.key() {
                    ast::Expr::Str(s) => (s.get().to_string(), k.expr()),
                    _ => return None,
                },
                ast::DictItem::Spread(_) => return None,
            };
            let (kind, text) = written(value);
            let inner = match value {
                ast::Expr::Dict(dict) => entries(dict),
                _ => Vec::new(),
            };
            (kind != SettingKind::Code).then_some(Setting {
                key,
                kind,
                value: Some(text),
                default: String::new(),
                help: String::new(),
                entries: inner,
            })
        })
        .collect()
}

/// The named arguments of a call.
fn arguments<'a>(args: &LinkedNode<'a>) -> impl Iterator<Item = (LinkedNode<'a>, ast::Named<'a>)> {
    args.children()
        .filter_map(|n| n.get().cast::<ast::Named>().map(|named| (n.clone(), named)))
}

/// The settings of the template the document uses, if it uses one that is
/// installed.
pub fn template_settings(text: &str, packages: &Packages) -> Option<Settings> {
    if !text.contains("#show") {
        return None;
    }
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let found = call(&root)?;
    let spec = PackageSpec::from_str(&found.package).ok()?;
    let folder = packages.find(&spec)?;
    let entry = packages::entry(&folder)?;
    let params = definition(&folder, &entry, &found.name, 4)?;
    let settings = params
        .into_iter()
        .map(|param| {
            let set = arguments(&found.args).find(|(_, n)| n.name().as_str() == param.key);
            let (kind, value, inner) = match set {
                Some((_, named)) => {
                    let (kind, value) = written(named.expr());
                    let inner = match named.expr() {
                        ast::Expr::Dict(dict) => entries(dict),
                        _ => Vec::new(),
                    };
                    (kind, Some(value), inner)
                }
                None => (unwritten(&param), None, Vec::new()),
            };
            Setting {
                key: param.key,
                kind,
                value,
                default: param.default,
                help: param.help,
                entries: inner,
            }
        })
        .collect();
    Some(Settings {
        name: found.name,
        settings,
    })
}

fn number(value: &str) -> bool {
    let source = Source::detached(format!("#({value})"));
    let root = LinkedNode::new(source.root());
    root.children().any(|n| {
        n.cast::<ast::Parenthesized>().is_some_and(|p| {
            matches!(
                p.expr(),
                ast::Expr::Int(_) | ast::Expr::Float(_) | ast::Expr::Numeric(_)
            )
        })
    })
}

/// `value` as Typst code.
pub(crate) fn literal(kind: SettingKind, value: &str) -> Option<String> {
    match kind {
        SettingKind::Text => Some(quoted(value)),
        SettingKind::Bool => matches!(value, "true" | "false").then(|| value.to_owned()),
        SettingKind::Number => number(value).then(|| value.to_owned()),
        SettingKind::Date => {
            let parts: Vec<u32> = value.split('-').filter_map(|p| p.parse().ok()).collect();
            match parts[..] {
                [y, m @ 1..=12, d @ 1..=31] => {
                    Some(format!("datetime(year: {y}, month: {m}, day: {d})"))
                }
                _ => None,
            }
        }
        SettingKind::Group | SettingKind::Code => None,
    }
}

/// The written value at `path`, and how it is edited.
fn value_at<'a>(node: LinkedNode<'a>, path: &[String]) -> Option<LinkedNode<'a>> {
    let Some((key, rest)) = path.split_first() else {
        return Some(node);
    };
    let child = node.children().find(|c| {
        c.get()
            .cast::<ast::Named>()
            .is_some_and(|n| n.name().as_str() == key)
            || c.get()
                .cast::<ast::Keyed>()
                .is_some_and(|k| matches!(k.key(), ast::Expr::Str(s) if s.get() == key.as_str()))
    })?;
    value_at(child.children().next_back()?, rest)
}

/// The argument at `range` with the comma and line that are only its own.
fn whole(text: &str, range: Range<usize>) -> Range<usize> {
    let line = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let after = &text[range.end..];
    let comma = after.strip_prefix(',').map_or(0, |_| 1);
    let mut end = range.end + comma;
    let mut start = range.start;
    if text[line..start].trim().is_empty() && text[end..].starts_with('\n') && comma == 1 {
        (start, end) = (line, end + 1);
    } else if comma == 1 {
        end += text[end..].len() - text[end..].trim_start_matches(' ').len();
    } else {
        // The last argument takes the comma before it.
        let before = text[..start].trim_end();
        if before.ends_with(',') {
            start = before.len() - 1;
        }
    }
    start..end
}

/// Where a new argument goes, and what is written there.
fn added(text: &str, args: &LinkedNode, argument: &str) -> (usize, String) {
    let positional = args.children().find(|c| {
        c.get()
            .cast::<ast::Expr>()
            .is_some_and(|_| c.kind() != SyntaxKind::Named)
    });
    let close = args
        .children()
        .rfind(|c| c.kind() == SyntaxKind::RightParen)
        .map_or(args.range().end, |c| c.offset());
    let at = positional.as_ref().map_or(close, |c| c.offset());
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let on_own_line = line > args.offset() && text[line..at].trim().is_empty();
    let before = text[..at].trim_end();
    let needs_comma = !before.ends_with([',', '(']);
    if on_own_line {
        let indent = match positional {
            Some(_) => text[line..at].to_owned(),
            None => format!("{}  ", &text[line..at]),
        };
        let previous = before.rfind('\n').map_or(0, |i| i + 1);
        // A comment ending the line above would swallow what is put after it.
        if before[previous..].contains("//") {
            (line, format!("{indent}{argument},\n"))
        } else {
            let comma = if needs_comma { "," } else { "" };
            (before.len(), format!("{comma}\n{indent}{argument},"))
        }
    } else {
        let lead = match (needs_comma, before.ends_with(',')) {
            (true, _) => ", ",
            (false, true) if text[..at].ends_with(',') => " ",
            _ => "",
        };
        let tail = if positional.is_some() { ", " } else { "" };
        (at, format!("{lead}{argument}{tail}"))
    }
}

impl Document {
    /// Sets or, with `None`, removes a template setting. `path` names the
    /// setting and any entries within it. Returns where `cursor` now is.
    pub fn set_setting(
        &mut self,
        path: &[String],
        value: Option<&str>,
        cursor: usize,
        packages: &Packages,
    ) -> Result<usize, EditError> {
        let settings = template_settings(self.text(), packages).ok_or(EditError::Protected)?;
        let (first, rest) = path.split_first().ok_or(EditError::Protected)?;
        let mut setting = settings
            .settings
            .into_iter()
            .find(|s| s.key == *first)
            .ok_or(EditError::Protected)?;
        for key in rest {
            setting = setting
                .entries
                .into_iter()
                .find(|s| s.key == *key)
                .ok_or(EditError::Protected)?;
        }
        let text = self.text().to_owned();
        let source = Source::detached(text.as_str());
        let root = LinkedNode::new(source.root());
        let args = call(&root).ok_or(EditError::Protected)?.args;
        let current = value_at(args.clone(), path);
        let (range, with) = match (value, current) {
            (Some(value), Some(node)) => {
                let content = node.kind() == SyntaxKind::ContentBlock;
                // Content stays content when what is typed is plain words.
                let written = if content
                    && !value.contains(['#', '[', ']', '$', '*', '_', '\\', '@', '<', '`', '/'])
                {
                    format!("[{value}]")
                } else {
                    literal(setting.kind, value).ok_or(EditError::Protected)?
                };
                (node.range(), written)
            }
            (Some(value), None) if rest.is_empty() => {
                let written = literal(setting.kind, value).ok_or(EditError::Protected)?;
                let (at, with) = added(&text, &args, &format!("{first}: {written}"));
                (at..at, with)
            }
            (None, Some(_)) if rest.is_empty() => {
                let (node, _) = arguments(&args)
                    .find(|(_, n)| n.name().as_str() == first)
                    .ok_or(EditError::Protected)?;
                (whole(&text, node.range()), String::new())
            }
            _ => return Err(EditError::Protected),
        };
        let cursor = if cursor >= range.end {
            cursor - range.len() + with.len()
        } else {
            cursor.min(range.start)
        };
        self.splice(range, with, cursor, cursor)?;
        Ok(cursor)
    }
}
