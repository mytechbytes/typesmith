//! QR codes and barcodes. One is a call that draws what a formula comes to,
//! using the package kept in the `tiaoma` folder beside the document.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::data;
use crate::document::{Document, Edit, EditError};
use crate::header;
use crate::picture::quoted;

const CODE: &str = "#dc-code(";
const MARKER: &str = "metadata(\"dc-code\")";

/// The folder, beside a document, that holds the drawing package.
pub const CODE_FOLDER: &str = "tiaoma";

macro_rules! vendored {
    ($($name:literal),*) => {
        [$(($name, include_bytes!(concat!("../vendor/tiaoma/", $name)) as &[u8])),*]
    };
}

/// The files of the package, to be written into that folder.
pub fn code_files() -> [(&'static str, &'static [u8]); 6] {
    vendored!(
        "lib.typ",
        "zint_typst_plugin.wasm",
        "typst.toml",
        "LICENSE",
        "LICENSE-BSD-3-CLAUSE",
        "3rdparty_license.html"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeKind {
    Qr,
    Code128,
}

impl CodeKind {
    fn name(self) -> &'static str {
        match self {
            CodeKind::Qr => "qr",
            CodeKind::Code128 => "code128",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Code {
    pub kind: CodeKind,
    /// The formula whose result is encoded.
    pub value: String,
    /// Centimetres.
    pub width: f64,
    pub height: f64,
}

pub(crate) fn write(code: &Code) -> Option<String> {
    let size = |v: f64| (0.5..=25.0).contains(&v).then(|| format!("{v}cm"));
    Some(format!(
        "{CODE}{MARKER}, {}, {}, {}, {}, {})",
        quoted(code.kind.name()),
        quoted(&code.value),
        data::compiled(&code.value)?,
        size(code.width)?,
        size(code.height)?
    ))
}

/// Reads a call written by this module, `#` included.
pub(crate) fn parse(source: &str) -> Option<Code> {
    if !source.starts_with(CODE) {
        return None;
    }
    let parsed = Source::detached(source);
    let call = LinkedNode::new(parsed.root())
        .children()
        .find(|c| c.kind() == SyntaxKind::FuncCall)?;
    let args = call.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let mut strings = Vec::new();
    let mut lengths = Vec::new();
    for arg in args.children() {
        match arg.get().cast::<ast::Expr>() {
            Some(ast::Expr::Str(s)) => strings.push(s.get().to_string()),
            Some(ast::Expr::Numeric(n)) => lengths.push(n.get().0),
            _ => {}
        }
    }
    let [kind, value] = strings.as_slice() else {
        return None;
    };
    let code = Code {
        kind: match kind.as_str() {
            "qr" => CodeKind::Qr,
            "code128" => CodeKind::Code128,
            _ => return None,
        },
        value: value.clone(),
        width: *lengths.first()?,
        height: *lengths.get(1)?,
    };
    (write(&code)? == source).then_some(code)
}

/// A code in a document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentCode {
    pub from: usize,
    pub to: usize,
    pub code: Code,
    /// The data it reads.
    pub uses: Vec<String>,
}

pub fn codes(text: &str) -> Vec<DocumentCode> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<DocumentCode>) {
        if node.kind() == SyntaxKind::FuncCall
            && let Some(from) = node.offset().checked_sub(1)
            && let Some(source) = text.get(from..node.range().end)
            && let Some(code) = parse(source)
        {
            out.push(DocumentCode {
                from,
                to: node.range().end,
                uses: data::uses(&code.value),
                code,
            });
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    if text.contains(CODE) {
        let source = Source::detached(text);
        walk(&LinkedNode::new(source.root()), text, &mut out);
    }
    out
}

pub(crate) fn range_at(codes: &[DocumentCode], offset: usize) -> Option<Range<usize>> {
    codes
        .iter()
        .find(|c| c.from <= offset && offset < c.to)
        .map(|c| c.from..c.to)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum CodeOp {
    Insert {
        from: usize,
        to: usize,
        code: Code,
        file: String,
    },
    Change {
        at: usize,
        code: Code,
    },
    Remove {
        at: usize,
    },
}

impl Document {
    pub fn code(&mut self, op: &CodeOp) -> Result<(usize, usize), EditError> {
        let steps = self.undo_steps();
        let result = self.code_steps(op);
        match result {
            Ok(_) => self.join_from(steps),
            Err(_) => self.roll_back(steps),
        }
        result
    }

    fn code_steps(&mut self, op: &CodeOp) -> Result<(usize, usize), EditError> {
        match op {
            CodeOp::Insert {
                from,
                to,
                code,
                file,
            } => {
                let (from, to) = (*from, *to);
                if from > to || self.text().get(from..to).is_none() {
                    return Err(EditError::InvalidOffset);
                }
                let written = write(code).ok_or(EditError::Protected)?;
                let at = if from < to {
                    let text = String::new();
                    self.apply(&Edit::Replace { from, to, text })?
                } else {
                    from
                };
                let end = self.put_code(at, written)?;
                let end = self.ensure_data(end, file)?;
                Ok((end, end))
            }
            CodeOp::Change { at, code } => {
                let found = self.code_from(*at)?;
                let written = write(code).ok_or(EditError::Protected)?;
                let end = found.from + written.len();
                self.splice(found.from..found.to, written, *at, end)?;
                // The functions may come from an earlier build.
                let file = data::data_file(self.text()).ok_or(EditError::Protected)?;
                let end = self.ensure_data(end, &file)?;
                Ok((end, end))
            }
            CodeOp::Remove { at } => {
                let found = self.code_from(*at)?;
                let mut range = found.from..found.to;
                if self.text()[range.end..].starts_with(';') {
                    range.end += 1;
                }
                let start = range.start;
                self.splice(range, String::new(), *at, start)?;
                Ok((start, start))
            }
        }
    }

    pub(crate) fn put_code(&mut self, at: usize, mut written: String) -> Result<usize, EditError> {
        if let Some(region) = header::region_at(self.text(), at, at) {
            let start = region.start;
            return self
                .within(region, at, false, |sub| {
                    let end = sub.put_code(at - start, written)?;
                    Ok((end, end))
                })
                .map(|end| end + start);
        }
        self.check(at)?;
        let end = at + written.len();
        if self.text()[at..].starts_with(['.', '(', '[']) {
            written.push(';');
        }
        self.splice(at..at, written, at, end)?;
        Ok(end)
    }

    fn code_from(&self, at: usize) -> Result<DocumentCode, EditError> {
        codes(self.text())
            .into_iter()
            .find(|c| c.from == at)
            .ok_or(EditError::Protected)
    }
}
