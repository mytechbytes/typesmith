use std::ops::Range;

use serde::Deserialize;
use typst_syntax::{LinkedNode, Source, SyntaxKind};
use unicode_segmentation::UnicodeSegmentation;

/// A visual editing operation. Offsets are UTF-8 byte offsets into the source.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Edit {
    Insert {
        at: usize,
        text: String,
    },
    Replace {
        from: usize,
        to: usize,
        text: String,
    },
    Backspace {
        at: usize,
    },
    Delete {
        at: usize,
    },
    Paragraph {
        at: usize,
    },
    LineBreak {
        at: usize,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum EditError {
    /// The edit would change code, markup structure or an expression.
    Protected,
    /// The offset is outside the text or inside a character.
    InvalidOffset,
}

struct Change {
    at: usize,
    removed: String,
    inserted: String,
    cursor_before: usize,
    cursor_after: usize,
    typing: bool,
}

/// Source text with undo history.
pub struct Document {
    source: Source,
    undo: Vec<Change>,
    redo: Vec<Change>,
    saved: String,
}

impl Document {
    pub fn new(text: String) -> Self {
        Self {
            source: Source::detached(text.clone()),
            undo: Vec::new(),
            redo: Vec::new(),
            saved: text,
        }
    }

    pub fn text(&self) -> &str {
        self.source.text()
    }

    pub fn is_dirty(&self) -> bool {
        self.source.text() != self.saved
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.source.text().to_owned();
    }

    /// Text that differs from what is on disk, as restored after a crash.
    pub fn restored(text: String, saved: String) -> Self {
        let mut document = Self::new(text);
        document.saved = saved;
        document
    }

    /// The line ending new lines should use.
    pub fn line_ending(&self) -> &'static str {
        if self.text().contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        }
    }

    /// Applies text from an editor that only knows `\n`. Lines outside the
    /// changed region keep their original endings.
    pub fn set_normalized(&mut self, new: &str) {
        let eol = self.line_ending();
        if eol == "\n" {
            return self.set_text(new);
        }
        let old = self.text().replace("\r\n", "\n");
        if old == new {
            return;
        }
        let prefix = common_prefix(&old, new);
        let suffix = common_suffix(&old[prefix..], &new[prefix..]);
        let from = self.original_offset(prefix);
        let to = self.original_offset(old.len() - suffix);
        let inserted = new[prefix..new.len() - suffix].replace('\n', eol);
        let cursor = from + inserted.len();
        let typing = inserted.chars().count() == 1;
        self.commit(from..to, inserted, from, cursor, typing);
    }

    /// Maps an offset in the `\n`-only text to the stored text.
    fn original_offset(&self, normalized: usize) -> usize {
        let mut seen = 0;
        let mut chars = self.text().char_indices().peekable();
        while let Some((index, c)) = chars.next() {
            if seen >= normalized {
                return index;
            }
            if !(c == '\r' && chars.peek().is_some_and(|(_, next)| *next == '\n')) {
                seen += c.len_utf8();
            }
        }
        self.text().len()
    }

    /// Replaces the whole text, as typed in Source view.
    pub fn set_text(&mut self, text: &str) {
        let old = self.text();
        if old == text {
            return;
        }
        let prefix = common_prefix(old, text);
        let suffix = common_suffix(&old[prefix..], &text[prefix..]);
        let range = prefix..old.len() - suffix;
        let inserted = text[prefix..text.len() - suffix].to_owned();
        let cursor = prefix + inserted.len();
        let typing = inserted.chars().count() == 1;
        self.commit(range, inserted, prefix, cursor, typing);
    }

    /// Applies a visual edit and returns the new cursor offset.
    pub fn apply(&mut self, edit: &Edit) -> Result<usize, EditError> {
        let eol = self.line_ending();
        match edit {
            Edit::Insert { at, text } => self.type_text(*at..*at, &paragraphs(text, eol)),
            Edit::Replace { from, to, text } => self.type_text(*from..*to, &paragraphs(text, eol)),
            Edit::Backspace { at } => {
                let range = self.backward(*at)?;
                self.patch(range, "", *at, false)
            }
            Edit::Delete { at } => {
                let range = self.forward(*at)?;
                self.patch(range, "", *at, false)
            }
            Edit::Paragraph { at } => self.patch(*at..*at, &eol.repeat(2), *at, false),
            Edit::LineBreak { at } => self.patch(*at..*at, &format!(" \\{eol}"), *at, false),
        }
    }

    pub fn undo(&mut self) -> Option<usize> {
        let change = self.undo.pop()?;
        let end = change.at + change.inserted.len();
        self.source.edit(change.at..end, &change.removed);
        let cursor = change.cursor_before;
        self.redo.push(change);
        Some(cursor)
    }

    pub fn redo(&mut self) -> Option<usize> {
        let change = self.redo.pop()?;
        let end = change.at + change.removed.len();
        self.source.edit(change.at..end, &change.inserted);
        let cursor = change.cursor_after;
        self.undo.push(change);
        Some(cursor)
    }

    fn check(&self, at: usize) -> Result<(), EditError> {
        self.text()
            .is_char_boundary(at)
            .then_some(())
            .ok_or(EditError::InvalidOffset)
    }

    fn type_text(&mut self, range: Range<usize>, text: &str) -> Result<usize, EditError> {
        self.check(range.start)?;
        self.check(range.end)?;
        if range.start > range.end {
            return Err(EditError::InvalidOffset);
        }
        let escaped = escape(&self.text()[..range.start], text, &self.text()[range.end..]);
        let cursor = range.start;
        self.patch(range.clone(), &escaped, cursor, true)
            .or_else(|error| {
                // A `;` ends a preceding code expression such as `#name`. Anywhere
                // else it would be printed, so it must parse as a terminator.
                let with = format!(";{escaped}");
                let mut candidate = self.source.clone();
                candidate.edit(range.clone(), &with);
                let terminator = LinkedNode::new(candidate.root())
                    .leaf_at(range.start, typst_syntax::Side::After)
                    .is_some_and(|leaf| leaf.kind() == SyntaxKind::Semicolon);
                if terminator {
                    self.patch(range, &with, cursor, true)
                } else {
                    Err(error)
                }
            })
    }

    /// Replaces `range` if the result changes only prose.
    fn patch(
        &mut self,
        range: Range<usize>,
        with: &str,
        cursor_before: usize,
        typing: bool,
    ) -> Result<usize, EditError> {
        self.check(range.start)?;
        self.check(range.end)?;
        let mut candidate = self.source.clone();
        candidate.edit(range.clone(), with);
        if protected(&self.source) != protected(&candidate) {
            return Err(EditError::Protected);
        }
        let cursor = range.start + with.len();
        self.commit(range, with.to_owned(), cursor_before, cursor, typing);
        Ok(cursor)
    }

    fn commit(
        &mut self,
        range: Range<usize>,
        inserted: String,
        cursor_before: usize,
        cursor_after: usize,
        typing: bool,
    ) {
        let removed = self.text()[range.clone()].to_owned();
        self.source.edit(range.clone(), &inserted);
        self.redo.clear();
        // Consecutive typing within a word is one undo step.
        if typing
            && removed.is_empty()
            && !inserted.starts_with(char::is_whitespace)
            && let Some(last) = self.undo.last_mut()
            && last.typing
            && last.removed.is_empty()
            && last.cursor_after == range.start
        {
            last.inserted.push_str(&inserted);
            last.cursor_after = cursor_after;
            return;
        }
        self.undo.push(Change {
            at: range.start,
            removed,
            inserted,
            cursor_before,
            cursor_after,
            typing,
        });
    }

    fn backward(&self, at: usize) -> Result<Range<usize>, EditError> {
        self.check(at)?;
        if at == 0 {
            return Err(EditError::Protected);
        }
        let root = LinkedNode::new(self.source.root());
        let leaf = root
            .leaf_at(at, typst_syntax::Side::Before)
            .ok_or(EditError::Protected)?;
        let whole = match leaf.kind() {
            SyntaxKind::Escape | SyntaxKind::Shorthand | SyntaxKind::Linebreak => {
                leaf.range().end == at
            }
            SyntaxKind::Parbreak => true,
            SyntaxKind::Space => leaf.leaf_text().contains('\n'),
            _ => false,
        };
        if whole {
            return Ok(leaf.range().start..at);
        }
        Ok(at - last_unit(&self.text()[..at])..at)
    }

    fn forward(&self, at: usize) -> Result<Range<usize>, EditError> {
        self.check(at)?;
        if at >= self.text().len() {
            return Err(EditError::Protected);
        }
        let root = LinkedNode::new(self.source.root());
        let leaf = root
            .leaf_at(at, typst_syntax::Side::After)
            .ok_or(EditError::Protected)?;
        let whole = match leaf.kind() {
            SyntaxKind::Escape | SyntaxKind::Shorthand | SyntaxKind::Linebreak => {
                leaf.range().start == at
            }
            SyntaxKind::Parbreak => true,
            SyntaxKind::Space => leaf.leaf_text().contains('\n'),
            _ => false,
        };
        if whole {
            return Ok(at..leaf.range().end);
        }
        let len = self.text()[at..].graphemes(true).next().map_or(0, str::len);
        Ok(at..at + len)
    }
}

/// Each pasted line becomes its own paragraph.
fn paragraphs(text: &str, eol: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', &eol.repeat(2))
}

/// Bytes removed by one Backspace. Emoji sequences go as a whole, while
/// combining marks such as Devanagari matras are removed one at a time.
fn last_unit(before: &str) -> usize {
    let grapheme = before.graphemes(true).next_back().unwrap_or("");
    let emoji = grapheme
        .chars()
        .any(|c| c == '\u{200d}' || c >= '\u{1f000}');
    if emoji || grapheme == "\r\n" {
        grapheme.len()
    } else {
        before.chars().next_back().map_or(0, char::len_utf8)
    }
}

/// Escapes typed text so that Typst shows it literally.
fn escape(before: &str, text: &str, after: &str) -> String {
    let mut out = String::new();
    let line = before.rsplit('\n').next().unwrap_or("");
    let mut line = line.trim_start().to_owned();
    let mut previous = before.chars().next_back();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied().or_else(|| after.chars().next());
        let special = match c {
            '\\' | '#' | '$' | '*' | '_' | '`' | '<' | '>' | '@' | '[' | ']' | '~' => true,
            '/' => line.is_empty() || previous == Some('/') || matches!(next, Some('/' | '*')),
            '=' | '+' => line.is_empty(),
            '-' => line.is_empty() || previous == Some('-'),
            '.' => {
                previous == Some('.')
                    || (!line.is_empty() && line.chars().all(|c| c.is_ascii_digit()))
            }
            _ => false,
        };
        if special {
            out.push('\\');
        }
        out.push(c);
        previous = Some(c);
        if c == '\n' {
            line.clear();
        } else if !(line.is_empty() && c.is_whitespace()) {
            line.push(c);
        }
    }
    out
}

/// Every leaf that is not prose. A visual edit must leave this list unchanged.
fn protected(source: &Source) -> Vec<(SyntaxKind, String)> {
    fn walk(node: &LinkedNode, out: &mut Vec<(SyntaxKind, String)>) {
        if node.children().len() == 0 {
            if node.kind() == SyntaxKind::Semicolon {
                return;
            }
            let spacing =
                node.kind() == SyntaxKind::Space && node.parent_kind() == Some(SyntaxKind::Heading);
            let prose = spacing
                || matches!(
                    node.kind(),
                    SyntaxKind::Text
                        | SyntaxKind::Space
                        | SyntaxKind::Parbreak
                        | SyntaxKind::Linebreak
                        | SyntaxKind::Escape
                        | SyntaxKind::Shorthand
                        | SyntaxKind::SmartQuote
                        | SyntaxKind::Link
                ) && node.parent_kind().is_none_or(|k| k == SyntaxKind::Markup);
            // Empty markup and error nodes have no text of their own.
            if !prose && !(node.kind() == SyntaxKind::Markup && node.leaf_text().is_empty()) {
                out.push((node.kind(), node.leaf_text().to_string()));
            }
            return;
        }
        for child in node.children() {
            walk(&child, out);
        }
    }
    let mut out = Vec::new();
    walk(&LinkedNode::new(source.root()), &mut out);
    out
}

fn common_prefix(a: &str, b: &str) -> usize {
    a.char_indices()
        .zip(b.chars())
        .find(|((_, x), y)| x != y)
        .map_or_else(|| a.len().min(b.len()), |((i, _), _)| i)
}

fn common_suffix(a: &str, b: &str) -> usize {
    a.chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum()
}
