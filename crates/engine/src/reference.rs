//! Tables of contents, footnotes and endnotes. Contents and footnotes are
//! Typst's own. Typst has no endnotes, so the document is given two small
//! functions: one marks a note, the other lists them.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind, parse};

use crate::document::{Document, EditError};

const BEGIN: &str = "// notes:begin";
const END: &str = "// notes:end";

const DEFINITIONS: [&str; 14] = [
    BEGIN,
    "#let dc-notes = state(\"dc-notes\", ())",
    "#let dc-endnote(body) = context {",
    "  let number = dc-notes.get().len() + 1",
    "  dc-notes.update(notes => notes + (body,))",
    "  super(str(number))",
    "}",
    "#let dc-endnotes() = context {",
    "  let notes = dc-notes.final()",
    "  if notes.len() > 0 {",
    "    enum(..notes)",
    "  }",
    "}",
    END,
];

const LIST: [&str; 3] = ["#heading(numbering: none)[Notes]", "", "#dc-endnotes()"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentsKind {
    Headings,
    Figures,
    Tables,
}

impl ContentsKind {
    fn target(self) -> Option<&'static str> {
        match self {
            ContentsKind::Headings => None,
            ContentsKind::Figures => Some("figure.where(kind: image)"),
            ContentsKind::Tables => Some("figure.where(kind: table)"),
        }
    }
}

/// A list made by Typst's `outline`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Contents {
    pub from: usize,
    pub to: usize,
    pub kind: ContentsKind,
    /// As markup. Without one Typst supplies a heading in the document's language.
    pub title: Option<String>,
    /// Heading levels listed; all without it.
    pub depth: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    Foot,
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub from: usize,
    pub to: usize,
    pub kind: NoteKind,
    /// As markup.
    pub text: String,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct References {
    pub contents: Vec<Contents>,
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ReferenceOp {
    /// Puts a list on its own lines before the paragraph at `at`.
    InsertContents {
        at: usize,
        kind: ContentsKind,
    },
    /// Changes the list that starts at `at`.
    ChangeContents {
        at: usize,
        title: Option<String>,
        depth: Option<u32>,
    },
    InsertNote {
        at: usize,
        kind: NoteKind,
        text: String,
    },
    ChangeNote {
        at: usize,
        text: String,
    },
    /// Removes the contents or note that starts at `at`.
    Remove {
        at: usize,
    },
}

fn write_contents(kind: ContentsKind, title: Option<&str>, depth: Option<u32>) -> String {
    let mut args = Vec::new();
    if let Some(title) = title {
        args.push(format!("title: [{title}]"));
    }
    if let Some(target) = kind.target() {
        args.push(format!("target: {target}"));
    }
    if let Some(depth) = depth {
        args.push(format!("depth: {depth}"));
    }
    format!("#outline({})", args.join(", "))
}

fn write_note(kind: NoteKind, text: &str) -> String {
    match kind {
        NoteKind::Foot => format!("#footnote[{text}]"),
        NoteKind::End => format!("#dc-endnote[{text}]"),
    }
}

/// Markup that can sit between square brackets.
fn markup(text: &str) -> bool {
    let wrapped = format!("#[{text}]");
    let root = parse(&wrapped);
    root.errors_and_warnings().0.is_empty()
        && root
            .children()
            .nth(1)
            .is_some_and(|n| n.len() == wrapped.len() - 1)
}

/// The lines from a marker that begins them to one that ends them.
pub(crate) fn block_range(text: &str) -> Option<Range<usize>> {
    let start = text.find(BEGIN)?;
    let end = start + text[start..].find(END)? + END.len();
    Some(start..end)
}

type Listed = (ContentsKind, Option<String>, Option<u32>);

/// The settings of an `outline` call, if they are only ones written here.
fn contents_of(call: &LinkedNode, text: &str) -> Option<Listed> {
    let args = call.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let mut kind = ContentsKind::Headings;
    let (mut title, mut depth) = (None, None);
    for arg in args.children().filter(|c| c.kind() == SyntaxKind::Named) {
        let name = arg.get().cast::<ast::Named>()?.name();
        let value = &text[arg.children().next_back()?.range()];
        match name.as_str() {
            "title" => title = Some(value.strip_prefix('[')?.strip_suffix(']')?.to_owned()),
            "depth" => depth = Some(value.parse().ok()?),
            "target" => {
                kind = [ContentsKind::Figures, ContentsKind::Tables]
                    .into_iter()
                    .find(|k| k.target() == Some(value))?;
            }
            _ => return None,
        }
    }
    Some((kind, title, depth))
}

/// The contents lists and notes of a document, in order. Only those written as
/// this module writes them; anything else is left to Source view.
pub fn references(text: &str) -> References {
    fn walk(node: &LinkedNode, text: &str, out: &mut References) {
        if node.kind() == SyntaxKind::FuncCall
            && node
                .prev_sibling()
                .is_some_and(|p| p.kind() == SyntaxKind::Hash)
            && let Some(call) = node.get().cast::<ast::FuncCall>()
            && let ast::Expr::Ident(name) = call.callee()
        {
            let range = node.offset() - 1..node.range().end;
            let source = &text[range.clone()];
            if name.as_str() == "outline" {
                if let Some((kind, title, depth)) = contents_of(node, text)
                    && write_contents(kind, title.as_deref(), depth) == source
                {
                    out.contents.push(Contents {
                        from: range.start,
                        to: range.end,
                        kind,
                        title,
                        depth,
                    });
                }
            } else if let Some(kind) = match name.as_str() {
                "footnote" => Some(NoteKind::Foot),
                "dc-endnote" => Some(NoteKind::End),
                _ => None,
            } {
                let open = write_note(kind, "").len() - 1;
                if let Some(body) = source.get(open..source.len() - 1)
                    && write_note(kind, body) == source
                {
                    out.notes.push(Note {
                        from: range.start,
                        to: range.end,
                        kind,
                        text: body.to_owned(),
                    });
                }
            }
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let source = Source::detached(text);
    let mut out = References::default();
    walk(&LinkedNode::new(source.root()), text, &mut out);
    out
}

impl Document {
    /// Returns where the caret now is.
    pub fn reference(&mut self, op: &ReferenceOp, cursor: usize) -> Result<usize, EditError> {
        match op {
            ReferenceOp::InsertContents { at, kind } => {
                let code = write_contents(*kind, None, None);
                self.insert_block(*at, &code)
            }
            ReferenceOp::ChangeContents { at, title, depth } => {
                let found = references(self.text())
                    .contents
                    .into_iter()
                    .find(|c| c.from == *at)
                    .ok_or(EditError::Protected)?;
                let title = title.as_deref().filter(|t| !t.is_empty());
                if !title.is_none_or(markup) || depth.is_some_and(|d| !(1..=6).contains(&d)) {
                    return Err(EditError::Protected);
                }
                let written = write_contents(found.kind, title, *depth);
                self.rewrite_at(found.from..found.to, written, cursor)
            }
            ReferenceOp::InsertNote { at, kind, text } => self.insert_note(*at, *kind, text),
            ReferenceOp::ChangeNote { at, text } => {
                let found = self.note(*at)?;
                if !markup(text) {
                    return Err(EditError::Protected);
                }
                let written = write_note(found.kind, text);
                self.rewrite_at(found.from..found.to, written, cursor)
            }
            ReferenceOp::Remove { at } => self.remove_reference(*at, cursor),
        }
    }

    fn note(&self, at: usize) -> Result<Note, EditError> {
        references(self.text())
            .notes
            .into_iter()
            .find(|n| n.from == at)
            .ok_or(EditError::Protected)
    }

    fn rewrite_at(
        &mut self,
        range: Range<usize>,
        with: String,
        cursor: usize,
    ) -> Result<usize, EditError> {
        let after = if cursor >= range.end {
            cursor - range.len() + with.len()
        } else {
            cursor.min(range.start)
        };
        if self.text()[range.clone()] != with {
            self.splice(range, with, cursor, after)?;
        }
        Ok(after)
    }

    fn insert_block(&mut self, at: usize, code: &str) -> Result<usize, EditError> {
        if self.text().get(..at).is_none() {
            return Err(EditError::Protected);
        }
        let eol = self.line_ending();
        let line = self.text()[..at].rfind('\n').map_or(0, |i| i + 1);
        self.check(line)?;
        let written = format!("{code}{eol}{eol}");
        let after = at + written.len();
        self.splice(line..line, written, at, after)?;
        Ok(after)
    }

    fn insert_note(&mut self, at: usize, kind: NoteKind, text: &str) -> Result<usize, EditError> {
        if !markup(text) || self.text().get(..at).is_none() {
            return Err(EditError::Protected);
        }
        self.check(at)?;
        let steps = self.undo_steps();
        let mut written = write_note(kind, text);
        let mut end = at + written.len();
        if self.text()[at..].starts_with(['.', '(', '[']) {
            written.push(';');
        }
        self.splice(at..at, written, at, end)?;
        if kind == NoteKind::End {
            let eol = self.line_ending();
            if !self.text().contains(LIST[2]) {
                let gap = if self.text().ends_with('\n') {
                    eol.to_owned()
                } else {
                    eol.repeat(2)
                };
                let list = format!("{gap}{}{eol}", LIST.join(eol));
                let len = self.text().len();
                self.splice(len..len, list, end, end)?;
            }
            if block_range(self.text()).is_none() {
                let block = format!("{}{eol}{eol}", DEFINITIONS.join(eol));
                end += block.len();
                self.splice(0..0, block, end, end)?;
            }
        }
        self.join_from(steps);
        Ok(end)
    }

    fn remove_reference(&mut self, at: usize, cursor: usize) -> Result<usize, EditError> {
        let found = references(self.text());
        if let Some(contents) = found.contents.iter().find(|c| c.from == at) {
            let mut range = contents.from..contents.to;
            // A list alone on its lines takes the blank line after it.
            let eol = self.line_ending();
            let rest = &self.text()[range.end..];
            let alone = range.start == 0 || self.text()[..range.start].ends_with('\n');
            if alone && rest.starts_with(eol) {
                range.end += eol.len();
                if self.text()[range.end..].starts_with(eol) {
                    range.end += eol.len();
                }
            }
            return self.rewrite_at(range, String::new(), cursor);
        }
        let note = self.note(at)?;
        let steps = self.undo_steps();
        let mut range = note.from..note.to;
        if self.text()[range.end..].starts_with(';') {
            range.end += 1;
        }
        let mut cursor = self.rewrite_at(range, String::new(), cursor)?;
        let endnotes_left = references(self.text())
            .notes
            .iter()
            .any(|n| n.kind == NoteKind::End);
        if note.kind == NoteKind::End && !endnotes_left {
            // What was added for the first endnote goes with the last, unless
            // it has been edited since.
            let eol = self.line_ending();
            let list = format!("{eol}{}{eol}", LIST.join(eol));
            if let Some(start) = self.text().find(&list) {
                cursor = self.rewrite_at(start..start + list.len(), String::new(), cursor)?;
            }
            let block = format!("{}{eol}{eol}", DEFINITIONS.join(eol));
            if let Some(start) = self.text().find(&block) {
                cursor = self.rewrite_at(start..start + block.len(), String::new(), cursor)?;
            }
        }
        self.join_from(steps);
        Ok(cursor)
    }

    /// Backspace or Delete beside a note removes the whole of it.
    pub(crate) fn remove_note(
        &mut self,
        at: usize,
        backward: bool,
    ) -> Option<Result<usize, EditError>> {
        let text = self.text();
        let note = references(text).notes.into_iter().find(|n| {
            if backward {
                n.to == at || n.to + 1 == at && text[n.to..].starts_with(';')
            } else {
                n.from == at
            }
        })?;
        Some(self.remove_reference(note.from, at))
    }
}
