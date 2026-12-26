//! The code a document holds that no visual tool looks after: imports, set and
//! show rules, variables, functions and calls of Typst's programming features.

use std::ops::Range;
use std::sync::LazyLock;

use serde::Serialize;
use typst::{Library, LibraryExt};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind, parse};

use crate::citation;
use crate::data;
use crate::document::{Document, EditError};
use crate::header;
use crate::reference;
use crate::settings::{self, SettingKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeItemKind {
    Import,
    Set,
    Show,
    Variable,
    Function,
    Code,
}

/// A simple value within an item, edited as a box.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodeField {
    pub name: String,
    pub kind: SettingKind,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodeItem {
    pub from: usize,
    pub to: usize,
    pub kind: CodeItemKind,
    pub title: String,
    /// As written, `#` included.
    pub source: String,
    pub fields: Vec<CodeField>,
}

/// Functions of Typst's own that are part of programming rather than layout.
const PROGRAMMING: [&str; 8] = [
    "bibliography",
    "context",
    "counter",
    "here",
    "locate",
    "metadata",
    "query",
    "state",
];

static BUILTINS: LazyLock<Library> = LazyLock::new(Library::default);

/// The name a call chain starts with, as in `counter("a").step()`.
fn root_name(expr: ast::Expr) -> Option<String> {
    match expr {
        ast::Expr::Ident(name) => Some(name.to_string()),
        ast::Expr::FuncCall(call) => root_name(call.callee()),
        ast::Expr::FieldAccess(access) => root_name(access.target()),
        _ => None,
    }
}

/// Whether an expression is for the panel. Calls that draw something with a
/// function of Typst's own, and plain uses of a variable, are left to the page.
fn listed(expr: ast::Expr) -> bool {
    match expr {
        ast::Expr::Contextual(_)
        | ast::Expr::CodeBlock(_)
        | ast::Expr::Conditional(_)
        | ast::Expr::WhileLoop(_)
        | ast::Expr::ForLoop(_) => true,
        ast::Expr::FuncCall(_) | ast::Expr::FieldAccess(_) => root_name(expr).is_some_and(|name| {
            // The functions this application writes are handled where made.
            !name.starts_with("dc-")
                && !name.starts_with("data-")
                && (PROGRAMMING.contains(&name.as_str())
                    || BUILTINS.global.scope().get(&name).is_none())
        }),
        _ => false,
    }
}

/// The first line, shortened.
fn summary(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim_end();
    let short: String = line.chars().take(60).collect();
    if short.len() < text.len() {
        format!("{short}…")
    } else {
        short
    }
}

fn field(name: &str, expr: ast::Expr) -> Option<CodeField> {
    let (kind, value) = settings::written(expr);
    matches!(
        kind,
        SettingKind::Text | SettingKind::Number | SettingKind::Bool | SettingKind::Date
    )
    .then(|| CodeField {
        name: name.to_owned(),
        kind,
        value,
    })
}

/// What an item is and the values within it, each with its node's name.
fn describe(expr: ast::Expr) -> Option<(CodeItemKind, Vec<CodeField>)> {
    let named = |args: ast::Args| -> Vec<CodeField> {
        args.items()
            .filter_map(|arg| match arg {
                ast::Arg::Named(n) => field(n.name().as_str(), n.expr()),
                _ => None,
            })
            .collect()
    };
    Some(match expr {
        ast::Expr::ModuleImport(_) | ast::Expr::ModuleInclude(_) => {
            (CodeItemKind::Import, Vec::new())
        }
        ast::Expr::SetRule(rule) => (CodeItemKind::Set, named(rule.args())),
        ast::Expr::ShowRule(_) => (CodeItemKind::Show, Vec::new()),
        ast::Expr::LetBinding(binding) => match binding.kind() {
            ast::LetBindingKind::Closure(name) if !name.as_str().starts_with("dc-") => {
                (CodeItemKind::Function, Vec::new())
            }
            ast::LetBindingKind::Normal(_) => {
                let value = binding.init().and_then(|init| field("value", init));
                (CodeItemKind::Variable, value.into_iter().collect())
            }
            _ => return None,
        },
        _ if listed(expr) => (CodeItemKind::Code, Vec::new()),
        _ => return None,
    })
}

/// The code of a document, in order.
pub fn code_items(text: &str) -> Vec<CodeItem> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<CodeItem>) {
        let mut hash = None;
        for child in node.children() {
            if child.kind() == SyntaxKind::Hash {
                hash = Some(child.offset());
                continue;
            }
            if let Some(from) = hash.take()
                && let Some(expr) = child.get().cast::<ast::Expr>()
                && let Some((kind, fields)) = describe(expr)
            {
                let range = from..child.range().end;
                let source = text[range.clone()].to_owned();
                out.push(CodeItem {
                    from: range.start,
                    to: range.end,
                    kind,
                    title: summary(&source),
                    source,
                    fields,
                });
                continue;
            }
            walk(&child, text, out);
        }
    }
    let source = Source::detached(text);
    let mut out = Vec::new();
    walk(&LinkedNode::new(source.root()), text, &mut out);
    // The data functions are the application's own.
    for block in [data::block_range(text), reference::block_range(text)]
        .into_iter()
        .flatten()
    {
        out.retain(|item| !block.contains(&item.from));
    }
    let found = reference::references(text);
    let numbering = reference::numbering_range(text);
    out.retain(|item| {
        !found.links.iter().any(|l| l.from == item.from)
            && !found.targets.iter().any(|t| t.from == item.from)
            && !numbering.as_ref().is_some_and(|r| r.contains(&item.from))
    });
    out.retain(|item| !citation::is_list(text, item.from));
    // The list of endnotes is looked after with the notes.
    out.retain(|item| !item.source.starts_with("#dc-"));
    out
}

/// One piece of code that stands on its own without errors.
fn sound(code: &str) -> bool {
    code.starts_with('#') && parse(code).errors_and_warnings().0.is_empty()
}

/// Where a declaration goes: on a line before the block holding `at`, and
/// never on one that begins inside a call or other code of several lines.
fn line_before(text: &str, at: usize) -> usize {
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let around = |at: usize, but: &[SyntaxKind]| {
        root.children()
            .find(|c| c.range().start < at && at < c.range().end && !but.contains(&c.kind()))
            .map(|c| c.offset())
    };
    let line_of = |at: usize| text[..at].rfind('\n').map_or(0, |i| i + 1);
    let mut line = line_of(around(at, &[SyntaxKind::Text]).unwrap_or(at));
    // The space between blocks may run over a line's start; that is no matter.
    let loose = [SyntaxKind::Text, SyntaxKind::Space, SyntaxKind::Parbreak];
    while let Some(start) = around(line, &loose) {
        line = line_of(start);
    }
    line
}

impl Document {
    fn code_item(&self, at: usize) -> Result<CodeItem, EditError> {
        code_items(self.text())
            .into_iter()
            .find(|i| i.from == at)
            .ok_or(EditError::Protected)
    }

    /// Writes new code over the item at `at`; empty removes it. Returns where
    /// `cursor` now is.
    pub fn change_code(
        &mut self,
        at: usize,
        code: &str,
        cursor: usize,
    ) -> Result<usize, EditError> {
        let item = self.code_item(at)?;
        let code = code.trim_end();
        if !code.is_empty() && !sound(code) {
            return Err(EditError::Protected);
        }
        let mut range = item.from..item.to;
        if code.is_empty() {
            range = whole_line(self.text(), range);
        }
        self.replaced(range, code.to_owned(), cursor)
    }

    /// Changes one of an item's simple values.
    pub fn set_code_field(
        &mut self,
        at: usize,
        name: &str,
        value: &str,
        cursor: usize,
    ) -> Result<usize, EditError> {
        let item = self.code_item(at)?;
        let field = item
            .fields
            .iter()
            .find(|f| f.name == name)
            .ok_or(EditError::Protected)?;
        let written = settings::literal(field.kind, value).ok_or(EditError::Protected)?;
        let source = Source::detached(self.text());
        let range = value_range(&LinkedNode::new(source.root()), item.from + 1, name)
            .ok_or(EditError::Protected)?;
        self.replaced(range, written, cursor)
    }

    /// Inserts code at the caret. Rules, variables and imports go on their own
    /// line before the caret's paragraph, so that they apply to it.
    pub fn insert_code(&mut self, at: usize, code: &str) -> Result<usize, EditError> {
        let code = code.trim();
        if !sound(code) || self.text().get(..at).is_none() {
            return Err(EditError::Protected);
        }
        if let Some(region) = header::region_at(self.text(), at, at) {
            let start = region.start;
            return self
                .within(region, at, false, |sub| {
                    let end = sub.insert_code(at - start, code)?;
                    Ok((end, end))
                })
                .map(|end| end + start);
        }
        let declaration = ["#set ", "#show", "#let ", "#import ", "#include "]
            .iter()
            .any(|word| code.starts_with(word));
        if declaration {
            let line = line_before(self.text(), at);
            let written = format!("{code}{}", self.line_ending());
            let after = at + written.len();
            self.splice(line..line, written, at, after)?;
            return Ok(after);
        }
        self.check(at)?;
        let mut written = code.to_owned();
        let end = at + written.len();
        if self.text()[at..].starts_with(['.', '(', '[']) {
            written.push(';');
        }
        self.splice(at..at, written, at, end)?;
        Ok(end)
    }

    fn replaced(
        &mut self,
        range: Range<usize>,
        with: String,
        cursor: usize,
    ) -> Result<usize, EditError> {
        let cursor = if cursor >= range.end {
            cursor - range.len() + with.len()
        } else {
            cursor.min(range.start)
        };
        self.splice(range, with, cursor, cursor)?;
        Ok(cursor)
    }
}

/// An item alone on its line takes the line with it.
fn whole_line(text: &str, range: Range<usize>) -> Range<usize> {
    let line = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let rest = &text[range.end..];
    if text[line..range.start].trim().is_empty()
        && (rest.starts_with('\n') || rest.starts_with("\r\n"))
    {
        return line..range.end + rest.find('\n').map_or(0, |i| i + 1);
    }
    range
}

/// The value called `name` in the item whose expression starts at `from`.
fn value_range(node: &LinkedNode, from: usize, name: &str) -> Option<Range<usize>> {
    if node.offset() == from
        && let Some(expr) = node.get().cast::<ast::Expr>()
    {
        match expr {
            ast::Expr::LetBinding(_) => {
                return node.children().next_back().map(|c| c.range());
            }
            ast::Expr::SetRule(_) => {
                let args = node.children().find(|c| c.kind() == SyntaxKind::Args)?;
                return args
                    .children()
                    .find(|c| {
                        c.get()
                            .cast::<ast::Named>()
                            .is_some_and(|n| n.name().as_str() == name)
                    })?
                    .children()
                    .next_back()
                    .map(|c| c.range());
            }
            _ => {}
        }
    }
    node.children().find_map(|c| value_range(&c, from, name))
}
