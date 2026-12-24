//! Fields bound to the JSON file beside a document. Each is written as a call
//! to a small function, so data is only ever shown, never run as code.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, Edit, EditError};
use crate::header;
use crate::picture::quoted;

const HEAD: &str = "#let data-field(path) = { let value = json(";
const TAIL: &str = "); for key in path.split(\".\") { value = if type(value) == dictionary \
    { value.at(key, default: none) } else if type(value) == array and \
    key.match(regex(\"^[0-9]+$\")) != none { value.at(int(key), default: none) } }; \
    if type(value) in (str, int, float) { str(value) } else if type(value) == bool \
    { if value { \"Yes\" } else { \"No\" } } else { \"{{\" + path + \"}}\" } }";
const CALL: &str = "#data-field(";

/// A field in a document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DataField {
    pub from: usize,
    pub to: usize,
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum DataOp {
    /// Puts a field in place of `from..to`. `file` is used if the document
    /// does not name its data yet.
    Insert {
        from: usize,
        to: usize,
        path: String,
        file: String,
    },
    /// Points the field that starts at `at` to something else.
    Change {
        at: usize,
        path: String,
    },
    Remove {
        at: usize,
    },
}

/// Names separated by dots, such as `customer.name` or `items.0.price`.
pub fn is_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('.').all(|key| {
            !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_alphanumeric() || "_- ".contains(c))
                && key.trim() == key
        })
}

/// Reads a string literal as `quoted` writes it.
fn unquoted(text: &str) -> Option<(String, usize)> {
    let mut value = String::new();
    let mut chars = text.strip_prefix('"')?.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((value, at + 2)),
            '\\' => value.push(chars.next()?.1),
            _ => value.push(c),
        }
    }
    None
}

/// Where the function that reads the data is written, and the file it reads.
fn definition(text: &str) -> Option<(Range<usize>, String)> {
    let start = text.find(HEAD)?;
    let (file, length) = unquoted(&text[start + HEAD.len()..])?;
    let after = start + HEAD.len() + length;
    text[after..]
        .starts_with(TAIL)
        .then(|| (start..after + TAIL.len(), file))
}

/// The JSON file a document reads its fields from.
pub fn data_file(text: &str) -> Option<String> {
    definition(text).map(|d| d.1)
}

/// Where a rule must come after, if it is to use fields.
pub(crate) fn definition_end(text: &str) -> usize {
    definition(text).map_or(0, |(range, _)| {
        text[range.end..]
            .find('\n')
            .map_or(text.len(), |i| range.end + i + 1)
    })
}

fn write(path: &str) -> String {
    format!("{CALL}{})", quoted(path))
}

/// The path of a field, given exactly its source.
pub(crate) fn parse(text: &str) -> Option<String> {
    let (path, _) = unquoted(text.strip_prefix(CALL)?)?;
    (is_path(&path) && write(&path) == text).then_some(path)
}

/// Every field in the text, in order.
pub fn data_fields(text: &str) -> Vec<DataField> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<DataField>) {
        if node.kind() == SyntaxKind::FuncCall
            && let Some(from) = node.offset().checked_sub(1)
            && let Some(path) = text.get(from..node.range().end).and_then(parse)
        {
            let to = node.range().end;
            out.push(DataField { from, to, path });
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    if text.contains(CALL) {
        let source = Source::detached(text);
        walk(&LinkedNode::new(source.root()), text, &mut out);
    }
    out
}

/// A `{{path}}` that ends at `at`, as typed by hand.
pub fn typed_field(text: &str, at: usize) -> Option<DataField> {
    let before = text.get(..at)?.strip_suffix("}}")?;
    let open = before.rfind("{{")?;
    let path = before[open + 2..].trim();
    is_path(path).then(|| DataField {
        from: open,
        to: at,
        path: path.to_owned(),
    })
}

impl Document {
    /// Inserts, changes or removes a field as one undo step. Returns what to
    /// select.
    pub fn data_field(&mut self, op: &DataOp) -> Result<(usize, usize), EditError> {
        let steps = self.undo_steps();
        let result = self.data_steps(op);
        match result {
            Ok(_) => self.join_from(steps),
            Err(_) => self.roll_back(steps),
        }
        result
    }

    fn data_steps(&mut self, op: &DataOp) -> Result<(usize, usize), EditError> {
        match op {
            DataOp::Insert {
                from,
                to,
                path,
                file,
            } => {
                let (from, to) = (*from, *to);
                if from > to || self.text().get(from..to).is_none() || !is_path(path) {
                    return Err(EditError::InvalidOffset);
                }
                let at = if from < to {
                    let empty = String::new();
                    self.apply(&Edit::Replace {
                        from,
                        to,
                        text: empty,
                    })?
                } else {
                    from
                };
                let end = self.put_field(at, path)?;
                if definition(self.text()).is_some() {
                    return Ok((end, end));
                }
                let eol = self.line_ending();
                let written = format!("{HEAD}{}{TAIL}{}", quoted(file), eol.repeat(2));
                let shift = written.len();
                self.splice(0..0, written, end, end + shift)?;
                Ok((end + shift, end + shift))
            }
            DataOp::Change { at, path } => {
                let found = self.field_from(*at)?;
                if !is_path(path) {
                    return Err(EditError::Protected);
                }
                let written = write(path);
                let end = found.from + written.len();
                self.splice(found.from..found.to, written, *at, end)?;
                Ok((end, end))
            }
            DataOp::Remove { at } => {
                let found = self.field_from(*at)?;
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

    /// Writes a field at `at`, which may be in a header. Returns its end.
    fn put_field(&mut self, at: usize, path: &str) -> Result<usize, EditError> {
        if let Some(region) = header::region_at(self.text(), at, at) {
            let start = region.start;
            return self
                .within(region, at, false, |sub| {
                    let end = sub.put_field(at - start, path)?;
                    Ok((end, end))
                })
                .map(|end| end + start);
        }
        self.check(at)?;
        let mut written = write(path);
        let end = at + written.len();
        // What follows must not be read as part of the expression.
        let joins = |c: char| c.is_alphanumeric() || "_-.([".contains(c);
        if self.text()[at..].starts_with(joins) {
            written.push(';');
        }
        self.splice(at..at, written, at, end)?;
        Ok(end)
    }

    fn field_from(&self, at: usize) -> Result<DataField, EditError> {
        data_fields(self.text())
            .into_iter()
            .find(|f| f.from == at)
            .ok_or(EditError::Protected)
    }

    /// Backspace just after a field, or Delete just before one, takes it whole.
    pub(crate) fn remove_field(
        &mut self,
        at: usize,
        backward: bool,
    ) -> Option<Result<usize, EditError>> {
        let text = self.text();
        let found = data_fields(text).into_iter().find(|f| {
            if backward {
                f.to == at || f.to + 1 == at && text[f.to..].starts_with(';')
            } else {
                f.from == at
            }
        })?;
        let op = DataOp::Remove { at: found.from };
        Some(self.data_field(&op).map(|(cursor, _)| cursor))
    }
}
