use std::ops::Range;

use serde::Deserialize;
use typst_syntax::{LinkedNode, Source, SyntaxKind};
use unicode_segmentation::UnicodeSegmentation;

use crate::code;
use crate::comment::{self, without_comments};
use crate::data;
use crate::find::{Query, search};
use crate::format::{FormatOp, Styles, format, styles_of};
use crate::fragment::{Block, fragment, to_source};
use crate::header;
use crate::layout::{PAGE_FORMATS, page_field, page_field_before};
use crate::paragraph::{self, ListKind, ParagraphOp, paragraph_styles};
use crate::picture::{PictureOp, picture_before};
use crate::section::{self, Section};
use crate::styles::{self, Definition, StyleOp};
use crate::table;
use crate::track::{self, Reviewer, common_prefix, common_suffix};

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
    PageBreak {
        at: usize,
    },
    SectionBreak {
        at: usize,
    },
    /// Inserts the page number, or the number of pages.
    PageField {
        at: usize,
        count: bool,
        format: String,
    },
    /// Replaces a selection with formatted content.
    Paste {
        from: usize,
        to: usize,
        blocks: Vec<Block>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum EditError {
    /// The edit would change code, markup structure or an expression.
    Protected,
    /// The offset is outside the text or inside a character.
    InvalidOffset,
}

impl Edit {
    /// The text the edit touches.
    fn range(&self) -> (usize, usize) {
        match self {
            Edit::Insert { at, .. }
            | Edit::Backspace { at }
            | Edit::Delete { at }
            | Edit::Paragraph { at }
            | Edit::LineBreak { at }
            | Edit::PageBreak { at }
            | Edit::SectionBreak { at }
            | Edit::PageField { at, .. } => (*at, *at),
            Edit::Replace { from, to, .. } | Edit::Paste { from, to, .. } => (*from, *to),
        }
    }

    /// The same edit on text that starts `by` bytes later.
    fn shifted(&self, by: usize) -> Edit {
        let mut edit = self.clone();
        match &mut edit {
            Edit::Insert { at, .. }
            | Edit::Backspace { at }
            | Edit::Delete { at }
            | Edit::Paragraph { at }
            | Edit::LineBreak { at }
            | Edit::PageBreak { at }
            | Edit::SectionBreak { at }
            | Edit::PageField { at, .. } => *at -= by,
            Edit::Replace { from, to, .. } | Edit::Paste { from, to, .. } => {
                *from -= by;
                *to -= by;
            }
        }
        edit
    }
}

struct Change {
    at: usize,
    removed: String,
    inserted: String,
    cursor_before: usize,
    cursor_after: usize,
    typing: bool,
    /// Undone and redone together with the change before it.
    joined: bool,
}

/// What a find and replace did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Replaced {
    pub count: usize,
    pub skipped: usize,
    pub cursor: Option<usize>,
}

/// Source text with undo history.
pub struct Document {
    source: Source,
    undo: Vec<Change>,
    redo: Vec<Change>,
    saved: String,
    reviewer: Reviewer,
}

impl Document {
    pub fn new(text: String) -> Self {
        Self {
            source: Source::detached(text.clone()),
            undo: Vec::new(),
            redo: Vec::new(),
            saved: text,
            reviewer: Reviewer::default(),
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

    /// Whose changes are recorded while the document tracks them.
    pub fn set_reviewer(&mut self, reviewer: Reviewer) {
        self.reviewer = reviewer;
    }

    /// Applies a visual edit and returns the new cursor offset.
    pub fn apply(&mut self, edit: &Edit) -> Result<usize, EditError> {
        if self.text().contains("/*track*/") && track::tracking(self.text()).on {
            let by = self.reviewer.clone();
            // The trial copy inside must not record its own.
            return self.apply_tracked(edit, &by);
        }
        self.apply_plain(edit)
    }

    /// The edit itself, with nothing recorded.
    pub(crate) fn apply_plain(&mut self, edit: &Edit) -> Result<usize, EditError> {
        // A comment's marker is stepped over, never deleted a character at a time.
        match edit {
            Edit::Backspace { at } => {
                if let Some(start) = comment::marker_before(self.text(), *at) {
                    return self.apply_plain(&Edit::Backspace { at: start });
                }
            }
            Edit::Delete { at } => {
                if let Some(end) = comment::marker_after(self.text(), *at) {
                    return self.apply_plain(&Edit::Delete { at: end });
                }
            }
            _ => {}
        }
        let (from, to) = edit.range();
        if table::splits(self.text(), from, to) {
            return Err(EditError::Protected);
        }
        if let Edit::Backspace { at } = edit
            && self.text().is_char_boundary(*at)
            && let Some(result) = self
                .backspace_inline(*at)
                .or_else(|| self.backspace_component(*at))
        {
            return result;
        }
        if let Some(region) = header::region_at(self.text(), from, to) {
            // Pages cannot be broken inside a header.
            if matches!(edit, Edit::PageBreak { .. } | Edit::SectionBreak { .. }) {
                return Err(EditError::Protected);
            }
            let inner = edit.shifted(region.start);
            let typing = matches!(edit, Edit::Insert { text, .. } if text.chars().count() == 1);
            return self
                .within(region.clone(), from, typing, |sub| {
                    let cursor = sub.apply_plain(&inner)?;
                    Ok((cursor, cursor))
                })
                .map(|cursor| cursor + region.start);
        }
        let eol = self.line_ending();
        match edit {
            Edit::Insert { at, text } => self.type_text(*at..*at, &paragraphs(text, eol)),
            Edit::Replace { from, to, text } => self.replace(*from..*to, &paragraphs(text, eol)),
            Edit::Paste { from, to, blocks } => self.paste(*from..*to, blocks),
            Edit::Backspace { at } => {
                self.check(*at)?;
                if let Some(length) = page_field_before(&self.text()[..*at]) {
                    let start = at - length;
                    self.commit(start..*at, String::new(), *at, start, false);
                    return Ok(start);
                }
                if let Some(result) = self.remove_field(*at, true) {
                    return result;
                }
                if let Some(result) = self.remove_note(*at, true) {
                    return result;
                }
                if let Some(result) = self.remove_cite(*at, true) {
                    return result;
                }
                if let Some(length) = picture_before(&self.text()[..*at]) {
                    let start = at - length;
                    let (cursor, _) = self.picture(&PictureOp::Remove { at: start })?;
                    return Ok(cursor);
                }
                if let Some(result) = self.remove_break(*at) {
                    return result;
                }
                if let Some(change) = paragraph::remove_empty(&self.source, *at) {
                    return self.reshape(change, *at);
                }
                // At the start of a heading or list item, only the marker goes.
                if let Some(start) = self.marker_before(*at) {
                    return self.erase(start..*at, *at);
                }
                let range = self.backward(*at)?;
                self.patch(range.clone(), "", *at, false)
                    .or_else(|_| self.erase(range, *at))
            }
            Edit::Delete { at } => {
                if let Some(result) = self.remove_field(*at, false) {
                    return result;
                }
                if let Some(result) = self.remove_note(*at, false) {
                    return result;
                }
                if let Some(result) = self.remove_cite(*at, false) {
                    return result;
                }
                let mut range = self.forward(*at)?;
                // Joining the next block takes its marker with it.
                if let Some(end) = self.marker_after(range.end) {
                    range.end = end;
                    return self.erase(range, *at);
                }
                self.patch(range.clone(), "", *at, false)
                    .or_else(|_| self.erase(range, *at))
            }
            Edit::Paragraph { at } => {
                self.check(*at)?;
                if let Some(result) = self.next_item(*at) {
                    result
                } else if let Some(change) = paragraph::split(&self.source, *at, eol) {
                    self.reshape(change, *at)
                } else {
                    self.patch(*at..*at, &eol.repeat(2), *at, false)
                }
            }
            Edit::PageBreak { at } => self.page_break(*at, "#pagebreak()"),
            Edit::SectionBreak { at } => {
                let block = Section::default().write(eol);
                self.page_break(*at, &block)
            }
            Edit::PageField { at, count, format } => self.page_field(*at, *count, format),
            Edit::LineBreak { at } => self.patch(*at..*at, &format!(" \\{eol}"), *at, false),
        }
    }

    /// Formats a selection and returns where it ends up.
    pub fn format(
        &mut self,
        from: usize,
        to: usize,
        op: &FormatOp,
    ) -> Result<(usize, usize), EditError> {
        self.check(from)?;
        self.check(to)?;
        if table::splits(self.text(), from, to) {
            return Err(EditError::Protected);
        }
        if let Some(region) = header::region_at(self.text(), from, to) {
            let start = region.start;
            return self
                .within(region, to, false, |sub| {
                    let (a, b) = sub.format(from - start, to - start, op)?;
                    Ok(((a, b), b))
                })
                .map(|(a, b)| (a + start, b + start));
        }
        if from >= to {
            return Err(EditError::InvalidOffset);
        }
        let done = format(&self.source, from..to, op).ok_or(EditError::Protected)?;
        let changes: Vec<_> = done
            .changes
            .iter()
            .map(|(range, with)| (range.clone(), with.as_str()))
            .collect();
        self.rewrite(&changes, to, done.selection.end)?;
        Ok((done.selection.start, done.selection.end))
    }

    /// Changes paragraph settings or lists and returns where the selection ends up.
    pub fn paragraph(
        &mut self,
        from: usize,
        to: usize,
        op: &ParagraphOp,
    ) -> Result<(usize, usize), EditError> {
        self.check(from)?;
        self.check(to)?;
        if table::splits(self.text(), from, to) {
            return Err(EditError::Protected);
        }
        if let Some(region) = header::region_at(self.text(), from, to) {
            let start = region.start;
            return self
                .within(region, to, false, |sub| {
                    let (a, b) = sub.paragraph(from - start, to - start, op)?;
                    Ok(((a, b), b))
                })
                .map(|(a, b)| (a + start, b + start));
        }
        if from > to {
            return Err(EditError::InvalidOffset);
        }
        // An empty line has no paragraph to change; a list starts with its marker.
        if let ParagraphOp::List { kind } = op
            && from == to
            && let Some(cursor) = self.start_list(from, *kind)
        {
            return Ok((cursor, cursor));
        }
        let done = paragraph::apply(&self.source, from, to, op, self.line_ending())
            .ok_or(EditError::Protected)?;
        let changes: Vec<_> = done
            .changes
            .iter()
            .map(|(range, with)| (range.clone(), with.as_str()))
            .collect();
        self.rewrite(&changes, to, done.selection.1)?;
        Ok(done.selection)
    }

    /// Puts a list marker on the empty line at `at`, if it is one.
    fn start_list(&mut self, at: usize, kind: ListKind) -> Option<usize> {
        let text = self.text();
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = text[at..].find(['\r', '\n']).map_or(text.len(), |i| at + i);
        if !text[start..end].trim().is_empty() {
            return None;
        }
        let marker = match kind {
            ListKind::Bullet => "- ",
            ListKind::Number => "+ ",
        };
        let cursor = start + marker.len();
        let mut candidate = self.source.clone();
        candidate.edit(start..end, marker);
        if broken(&candidate) && !broken(&self.source) {
            return None;
        }
        self.commit(start..end, marker.to_owned(), at, cursor, false);
        Some(cursor)
    }

    /// Commits a change of formatting, which must not change what the document
    /// says or lose a comment.
    fn rewrite(
        &mut self,
        changes: &[(Range<usize>, &str)],
        cursor_before: usize,
        cursor_after: usize,
    ) -> Result<(), EditError> {
        let candidate = self.edited(changes);
        let said = |text: &str| -> String {
            let blocks = fragment(text, 0, text.len());
            let words = blocks.iter().flat_map(|b| &b.runs).map(|r| r.text.as_str());
            let joined = words.collect::<String>().to_lowercase();
            joined.split_whitespace().collect()
        };
        let kept = comments(&self.source)
            .iter()
            .all(|c| candidate.text().contains(c.as_str()));
        if (broken(&candidate) && !broken(&self.source))
            || said(candidate.text()) != said(self.text())
            || !kept
        {
            return Err(EditError::Protected);
        }
        let start = changes.iter().map(|c| c.0.start).min().unwrap_or(0);
        let end = changes.iter().map(|c| c.0.end).max().unwrap_or(0);
        let after = self.text().len() - end;
        let inserted = candidate.text()[start..candidate.text().len() - after].to_owned();
        if inserted != self.text()[start..end] {
            self.commit(start..end, inserted, cursor_before, cursor_after, false);
        }
        Ok(())
    }

    pub fn undo(&mut self) -> Option<usize> {
        loop {
            let change = self.undo.pop()?;
            let end = change.at + change.inserted.len();
            self.source.edit(change.at..end, &change.removed);
            let (cursor, joined) = (change.cursor_before, change.joined);
            self.redo.push(change);
            if !joined {
                return Some(cursor);
            }
        }
    }

    pub fn redo(&mut self) -> Option<usize> {
        loop {
            let change = self.redo.pop()?;
            let end = change.at + change.removed.len();
            self.source.edit(change.at..end, &change.inserted);
            let cursor = change.cursor_after;
            self.undo.push(change);
            if !self.redo.last().is_some_and(|next| next.joined) {
                return Some(cursor);
            }
        }
    }

    pub(crate) fn check(&self, at: usize) -> Result<(), EditError> {
        self.text()
            .is_char_boundary(at)
            .then_some(())
            .ok_or(EditError::InvalidOffset)
    }

    /// Replaces a selection with typed text.
    fn replace(&mut self, range: Range<usize>, text: &str) -> Result<usize, EditError> {
        // Within one run of text, the replacement keeps its formatting.
        if !text.is_empty()
            && let Ok(cursor) = self.type_text(range.clone(), text)
        {
            return Ok(cursor);
        }
        let cursor = self.erase(range.clone(), range.end)?;
        if text.is_empty() {
            return Ok(cursor);
        }
        let inserted = self.type_text(cursor..cursor, text);
        self.join_last(inserted)
    }

    fn paste(&mut self, range: Range<usize>, blocks: &[Block]) -> Result<usize, EditError> {
        self.check(range.start)?;
        self.check(range.end)?;
        let selected = range.start < range.end;
        let at = if selected {
            self.erase(range.clone(), range.end)?
        } else {
            range.start
        };
        let text = self.text();
        let written = to_source(blocks, &text[..at], &text[at..], self.line_ending());
        let mut candidate = self.source.clone();
        candidate.edit(at..at, &written);
        // Pasting may add formatting but must not disturb what was there.
        let kept = protected(&candidate);
        let mut found = kept.iter();
        let intact = protected(&self.source)
            .iter()
            .all(|leaf| found.any(|other| (other.0, &other.1) == (leaf.0, &leaf.1)));
        let damaged = broken(&candidate) && !broken(&self.source);
        let inserted = if !intact || damaged {
            Err(EditError::Protected)
        } else {
            let cursor = at + written.len();
            self.commit(at..at, written, at, cursor, false);
            Ok(cursor)
        };
        if selected {
            self.join_last(inserted)
        } else {
            inserted
        }
    }

    /// Makes the change after an erase part of the same undo step. If it failed,
    /// the erase is taken back.
    fn join_last(&mut self, result: Result<usize, EditError>) -> Result<usize, EditError> {
        match result {
            Ok(cursor) => {
                if let Some(last) = self.undo.last_mut() {
                    last.joined = true;
                }
                Ok(cursor)
            }
            Err(error) => {
                self.undo();
                self.redo.pop();
                Err(error)
            }
        }
    }

    /// Removes the content of a selection. Code inside it stays, and formatting
    /// that is only partly selected stays around what is left.
    fn erase(&mut self, range: Range<usize>, cursor_before: usize) -> Result<usize, EditError> {
        self.check(range.start)?;
        self.check(range.end)?;
        let root = LinkedNode::new(self.source.root());
        let mut removed = Vec::new();
        let mut wrappers = Vec::new();
        collect(&root, &range, &mut removed, &mut wrappers);
        let Some(first) = removed.iter().map(|r: &Range<usize>| r.start).min() else {
            return Err(EditError::Protected);
        };
        let expected: Vec<_> = protected(&self.source)
            .into_iter()
            .filter(|leaf| {
                !removed
                    .iter()
                    .any(|r| r.start <= leaf.2.start && leaf.2.end <= r.end)
            })
            .map(|leaf| (leaf.0, leaf.1))
            .collect();
        let mut changes: Vec<(Range<usize>, &str)> =
            removed.iter().map(|r| (r.clone(), "")).collect();
        let (mut candidate, mut at) = (self.edited(&changes), first);
        let found: Vec<_> = protected(&candidate)
            .into_iter()
            .map(|leaf| (leaf.0, leaf.1))
            .collect();
        if found != expected {
            // `*` left inside a word would print, so use the function form.
            for (delimiter, replacement) in &wrappers {
                changes.push((delimiter.clone(), replacement));
                if delimiter.start < first {
                    at = at + replacement.len() - delimiter.len();
                }
            }
            candidate = self.edited(&changes);
            if wrappers.is_empty() || broken(&candidate) {
                return Err(EditError::Protected);
            }
        }
        let start = changes.iter().map(|c| c.0.start).min().unwrap_or(first);
        let end = changes.iter().map(|c| c.0.end).max().unwrap_or(first);
        let after = self.text().len() - end;
        let inserted = candidate.text()[start..candidate.text().len() - after].to_owned();
        self.commit(start..end, inserted, cursor_before, at, false);
        Ok(at)
    }

    fn edited(&self, changes: &[(Range<usize>, &str)]) -> Source {
        let mut changes = changes.to_vec();
        changes.sort_by_key(|c| std::cmp::Reverse(c.0.start));
        let mut text = self.text().to_owned();
        for (range, with) in changes {
            text.replace_range(range, with);
        }
        Source::detached(text)
    }

    /// The start of the heading or list marker that ends just before `at`.
    fn marker_before(&self, at: usize) -> Option<usize> {
        let root = LinkedNode::new(self.source.root());
        markers(&root)
            .into_iter()
            .find(|m| m.end == at)
            .map(|m| m.start)
    }

    /// The end of the heading or list marker that starts at `at`.
    pub(crate) fn marker_after(&self, at: usize) -> Option<usize> {
        let root = LinkedNode::new(self.source.root());
        markers(&root)
            .into_iter()
            .find(|m| m.start == at)
            .map(|m| m.end)
    }

    /// Enter in a list item starts the next item; in an empty one it ends the
    /// list. `None` means the offset is not in a list.
    fn next_item(&mut self, at: usize) -> Option<Result<usize, EditError>> {
        self.check(at).ok()?;
        let text = self.text();
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = text[at..].find(['\r', '\n']).map_or(text.len(), |i| at + i);
        let line = &text[start..end];
        let indent = line.len() - line.trim_start_matches(' ').len();
        let root = LinkedNode::new(self.source.root());
        let (marker, _) = markers(&root)
            .into_iter()
            .filter(|m| m.start == start + indent)
            .map(|m| (text[m.clone()].trim_end().to_owned(), m))
            .find(|(marker, _)| !marker.starts_with('='))?;
        let content = start + indent + marker.len() + 1;
        if at < content.min(end) {
            return None;
        }
        let eol = self.line_ending();
        if content >= end && at >= end {
            // Leave a blank line so that typing starts a paragraph.
            let lead = if start == 0 { "" } else { eol };
            let cursor = start + lead.len();
            self.commit(start..end, lead.to_owned(), at, cursor, false);
            return Some(Ok(cursor));
        }
        let next = if marker == "-" { "-" } else { "+" };
        let inserted = format!("{eol}{}{next} ", " ".repeat(indent));
        let cursor = at + inserted.len();
        self.commit(at..at, inserted, at, cursor, false);
        Some(Ok(cursor))
    }

    /// Puts a page break at the caret. A break cannot sit inside a container,
    /// so a wrapped paragraph is split first and a heading or item is followed.
    fn page_break(&mut self, at: usize, mark: &str) -> Result<usize, EditError> {
        self.check(at)?;
        let eol = self.line_ending();
        let gap = eol.repeat(2);
        let root = LinkedNode::new(self.source.root());
        let block = root
            .children()
            .find(|c| c.range().start < at && at <= c.range().end);
        let plain = block.as_ref().is_none_or(|c| {
            matches!(
                c.kind(),
                SyntaxKind::Text
                    | SyntaxKind::Space
                    | SyntaxKind::Parbreak
                    | SyntaxKind::SmartQuote
                    | SyntaxKind::Escape
            )
        });
        let mut joined = false;
        let mut place = at;
        if !plain {
            let range = block.expect("not plain").range();
            let wrapped = paragraph::split(&self.source, at, eol);
            // The middle of a wrapped paragraph: both halves keep its settings.
            match wrapped {
                Some(change) if change.range.start == at && at < range.end => {
                    self.reshape(change, at)?;
                    joined = true;
                    place = at + self.text()[at..].find(&gap).map_or(0, |i| i + gap.len());
                }
                _ => place = range.end,
            }
        }
        let before = self.text()[..place].trim_end().len();
        let after = self.text().len() - self.text()[place..].trim_start().len();
        let range = before..after.max(before);
        let lead = if before == 0 { "" } else { &gap };
        let written = format!("{lead}{mark}{gap}");
        let cursor = range.start + written.len();
        let mut candidate = self.source.clone();
        candidate.edit(range.clone(), &written);
        let result = if broken(&candidate) && !broken(&self.source) {
            Err(EditError::Protected)
        } else {
            self.commit(range, written, at, cursor, false);
            Ok(cursor)
        };
        if joined {
            self.join_last(result)
        } else {
            result
        }
    }

    /// Backspace just after a page or section break takes the break away.
    fn remove_break(&mut self, at: usize) -> Option<Result<usize, EditError>> {
        const PAGE: &str = "#pagebreak()";
        let before = self.text()[..at].trim_end();
        let start = if before.ends_with(section::END) {
            section::blocks(before).last()?.start
        } else {
            before.strip_suffix(PAGE)?.len()
        };
        let start = self.text()[..start].trim_end().len();
        let between = &self.text()[before.len()..at];
        if !between.contains('\n') {
            return None;
        }
        let kept = if start == 0 {
            String::new()
        } else {
            self.line_ending().repeat(2)
        };
        let cursor = start + kept.len();
        self.commit(start..at, kept, at, cursor, false);
        Some(Ok(cursor))
    }

    /// Replaces `range` with source the Studio wrote, if it still parses.
    pub(crate) fn splice(
        &mut self,
        range: Range<usize>,
        with: String,
        cursor_before: usize,
        cursor_after: usize,
    ) -> Result<(), EditError> {
        let mut candidate = self.source.clone();
        candidate.edit(range.clone(), &with);
        if broken(&candidate) && !broken(&self.source) {
            return Err(EditError::Protected);
        }
        self.commit(range, with, cursor_before, cursor_after, false);
        Ok(())
    }

    /// Writes comment markers into `range`, which is refused unless they read
    /// as comments and the rest of the source means what it did.
    pub(crate) fn insert_markers(
        &mut self,
        range: Range<usize>,
        with: String,
        cursor_before: usize,
        cursor_after: usize,
    ) -> Result<(), EditError> {
        let mut candidate = self.source.clone();
        candidate.edit(range.clone(), &with);
        let code = |source: &Source| -> Vec<_> {
            protected(source)
                .into_iter()
                .filter(|l| l.0 != SyntaxKind::BlockComment)
                .map(|l| (l.0, l.1))
                .collect()
        };
        let added = comments(&candidate).len() == comments(&self.source).len() + 2;
        if !added || code(&candidate) != code(&self.source) || broken(&candidate) {
            return Err(EditError::Protected);
        }
        self.commit(range, with, cursor_before, cursor_after, false);
        Ok(())
    }

    /// Writes `marked`, which is `plain` with review markers in it. It is
    /// refused unless every marker reads as one and the code is that of `plain`.
    pub(crate) fn replace_marked(
        &mut self,
        marked: &str,
        plain: &str,
        cursor_before: usize,
        cursor_after: usize,
    ) -> Result<(), EditError> {
        let candidate = Source::detached(marked.to_owned());
        let plain_source = Source::detached(plain.to_owned());
        let code = |source: &Source| -> Vec<_> {
            protected(source)
                .into_iter()
                .filter(|l| l.0 != SyntaxKind::BlockComment)
                .map(|l| (l.0, l.1))
                .collect()
        };
        // The markers must not be what keeps words apart, or accepting the
        // change would glue them.
        let accepted = Source::detached(without_comments(marked));
        if accepted.text() != without_comments(plain)
            || code(&candidate) != code(&plain_source)
            || code(&candidate) != code(&accepted)
            || (broken(&candidate) && !broken(&self.source))
        {
            return Err(EditError::Protected);
        }
        let head = common_prefix(self.text(), marked);
        let tail = common_suffix(&self.text()[head..], &marked[head..]);
        let range = head..self.text().len() - tail;
        let inserted = marked[head..marked.len() - tail].to_owned();
        self.commit(range, inserted, cursor_before, cursor_after, false);
        Ok(())
    }

    /// Runs a command on a header or footer as if it were the whole document,
    /// so that nothing reaches outside its brackets.
    pub(crate) fn within<T>(
        &mut self,
        region: Range<usize>,
        cursor_before: usize,
        typing: bool,
        run: impl FnOnce(&mut Document) -> Result<(T, usize), EditError>,
    ) -> Result<T, EditError> {
        let old = self.text()[region.clone()].to_owned();
        let mut sub = Document::new(old.clone());
        let (result, cursor) = run(&mut sub)?;
        let new = sub.text();
        if new != old {
            let prefix = common_prefix(&old, new);
            let suffix = common_suffix(&old[prefix..], &new[prefix..]);
            let range = region.start + prefix..region.end - suffix;
            let inserted = new[prefix..new.len() - suffix].to_owned();
            self.commit(
                range,
                inserted,
                cursor_before,
                region.start + cursor,
                typing,
            );
        }
        Ok(result)
    }

    fn page_field(&mut self, at: usize, count: bool, format: &str) -> Result<usize, EditError> {
        self.check(at)?;
        if !PAGE_FORMATS.contains(&format) {
            return Err(EditError::Protected);
        }
        let mut written = page_field(count, format);
        // What follows must not be read as part of the expression.
        if self.text()[at..].starts_with(|c: char| c.is_alphanumeric() || "_-.([".contains(c)) {
            written.push(';');
        }
        let cursor = at + written.len();
        let mut candidate = self.source.clone();
        candidate.edit(at..at, &written);
        if broken(&candidate) && !broken(&self.source) {
            return Err(EditError::Protected);
        }
        self.commit(at..at, written, at, cursor, false);
        Ok(cursor)
    }

    /// Makes a change that moves wrappers about, checking the source still parses.
    fn reshape(&mut self, change: paragraph::Split, at: usize) -> Result<usize, EditError> {
        let mut candidate = self.source.clone();
        candidate.edit(change.range.clone(), &change.text);
        if broken(&candidate) && !broken(&self.source) {
            return Err(EditError::Protected);
        }
        self.commit(change.range, change.text, at, change.cursor, false);
        Ok(change.cursor)
    }

    pub(crate) fn undo_steps(&self) -> usize {
        self.undo.len()
    }

    /// Makes the changes made after `steps` one undo step.
    pub(crate) fn join_from(&mut self, steps: usize) {
        for change in self.undo.iter_mut().skip(steps + 1) {
            change.joined = true;
        }
    }

    /// Takes back the changes made after `steps`.
    pub(crate) fn roll_back(&mut self, steps: usize) {
        while self.undo.len() > steps {
            self.undo();
            self.redo.pop();
        }
    }

    /// Applies, changes or creates a named style, as one undo step.
    pub fn style(
        &mut self,
        from: usize,
        to: usize,
        op: &StyleOp,
    ) -> Result<(usize, usize), EditError> {
        self.check(from)?;
        self.check(to)?;
        if header::region_at(self.text(), from, to).is_some() {
            return Err(EditError::Protected);
        }
        if from > to {
            return Err(EditError::InvalidOffset);
        }
        let steps = self.undo.len();
        let result = self.style_steps(from, to, op);
        match result {
            Ok(_) => self.join_from(steps),
            Err(_) => self.roll_back(steps),
        }
        result
    }

    fn style_steps(
        &mut self,
        mut from: usize,
        mut to: usize,
        op: &StyleOp,
    ) -> Result<(usize, usize), EditError> {
        match op {
            StyleOp::Modify { id, based_on, look } => {
                let mut definitions = styles::managed(self.text()).ok_or(EditError::Protected)?;
                let base = based_on
                    .as_ref()
                    .filter(|_| id != "normal" && styles::heading_level(id).is_none());
                if !styles::usable(look) {
                    return Err(EditError::Protected);
                }
                if let Some(base) = base {
                    if styles::heading_level(base).is_some() || base == id {
                        return Err(EditError::Protected);
                    }
                    styles::require(&mut definitions, base).ok_or(EditError::Protected)?;
                }
                if !definitions.contains_key(id) {
                    styles::require(&mut definitions, id).ok_or(EditError::Protected)?;
                }
                definitions.insert(
                    id.clone(),
                    Definition {
                        based_on: base.cloned(),
                        look: look.clone(),
                    },
                );
                let shift = self.define(&definitions, to)?;
                let moved = |at: usize| at.saturating_add_signed(shift);
                Ok((moved(from), moved(to)))
            }
            StyleOp::Apply { id } => {
                let heading = styles::heading_level(id).is_some();
                let defined = styles::functions(&self.source).contains(id);
                (from, to) = self.paragraph(from, to, &ParagraphOp::Style { id: id.clone() })?;
                if !heading && id != "normal" && !defined {
                    let mut definitions =
                        styles::managed(self.text()).ok_or(EditError::Protected)?;
                    styles::require(&mut definitions, id).ok_or(EditError::Protected)?;
                    let shift = self.define(&definitions, to)?;
                    from = from.saturating_add_signed(shift);
                    to = to.saturating_add_signed(shift);
                }
                Ok((from, to))
            }
            StyleOp::Create { name } => {
                let id = styles::slug(name).ok_or(EditError::Protected)?;
                let taken = styles::style_list(self.text()).iter().any(|s| s.id == id);
                let mut definitions = styles::managed(self.text()).ok_or(EditError::Protected)?;
                if taken {
                    return Err(EditError::Protected);
                }
                let character = styles_of(self.text(), from, to);
                let paragraph = paragraph_styles(self.text(), from, to);
                let mut look = Styles::new();
                for key in ["font", "size", "weight", "fill", "italic"] {
                    if let Some(value) = character.get(key) {
                        look.insert(key.into(), value.clone());
                    }
                }
                if character.contains_key("bold") {
                    look.insert("weight".into(), "bold".into());
                }
                for key in ["align", "above", "below"] {
                    if let Some(value) = paragraph.get(key).filter(|v| *v != "justify") {
                        look.insert(key.into(), value.clone());
                    }
                }
                // The style now says it, so the direct formatting goes.
                if from < to {
                    for style in ["bold", "italic"] {
                        if character.contains_key(style) {
                            let op = FormatOp::Toggle {
                                style: style.into(),
                            };
                            (from, to) = self.format(from, to, &op)?;
                        }
                    }
                    for style in ["font", "size", "weight", "fill"] {
                        if character.contains_key(style) {
                            let op = FormatOp::Set {
                                style: style.into(),
                                value: None,
                            };
                            (from, to) = self.format(from, to, &op)?;
                        }
                    }
                }
                let based_on = paragraph
                    .get("style")
                    .filter(|s| definitions.contains_key(*s) && *s != "normal")
                    .filter(|s| styles::heading_level(s).is_none())
                    .cloned();
                definitions.insert(id.clone(), Definition { based_on, look });
                (from, to) = self.paragraph(from, to, &ParagraphOp::Style { id: id.clone() })?;
                let shift = self.define(&definitions, to)?;
                let moved = |at: usize| at.saturating_add_signed(shift);
                Ok((moved(from), moved(to)))
            }
        }
    }

    /// Writes the style definitions and returns how far text after them moved.
    fn define(
        &mut self,
        definitions: &styles::Definitions,
        cursor: usize,
    ) -> Result<isize, EditError> {
        let eol = self.line_ending();
        let block = styles::block(definitions, eol).ok_or(EditError::Protected)?;
        let (range, inserted) = match styles::region(self.text()) {
            Some(range) => (range, block),
            None => (0..0, format!("{block}{}", eol.repeat(2))),
        };
        let shift = inserted.len() as isize - range.len() as isize;
        let mut candidate = self.source.clone();
        candidate.edit(range.clone(), &inserted);
        if broken(&candidate) && !broken(&self.source) {
            return Err(EditError::Protected);
        }
        if inserted != self.text()[range.clone()] {
            let after = cursor.saturating_add_signed(shift);
            self.commit(range, inserted, cursor, after, false);
        }
        Ok(shift)
    }

    /// Replaces the match that starts at `only`, or every match.
    pub fn replace_matches(
        &mut self,
        query: &Query,
        with: &str,
        only: Option<usize>,
    ) -> Result<Replaced, String> {
        let found = search(self.text(), query, with)?;
        let steps = self.undo.len();
        let mut done = Replaced::default();
        // Back to front, so that earlier matches keep their offsets.
        for hit in found.iter().rev() {
            if only.is_some_and(|at| at != hit.from) {
                continue;
            }
            let edit = Edit::Replace {
                from: hit.from,
                to: hit.to,
                text: hit.with.clone(),
            };
            match self.apply(&edit) {
                Ok(cursor) => {
                    done.count += 1;
                    done.cursor = Some(cursor);
                }
                Err(_) => done.skipped += 1,
            }
        }
        for change in self.undo.iter_mut().skip(steps + 1) {
            change.joined = true;
        }
        Ok(done)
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
        let kinds = |source: &Source| -> Vec<_> {
            protected(source).into_iter().map(|l| (l.0, l.1)).collect()
        };
        if kinds(&self.source) != kinds(&candidate) {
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
            joined: false,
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
pub(crate) fn escape(before: &str, text: &str, after: &str) -> String {
    let mut out = String::new();
    let mut line = before.rsplit('\n').next().unwrap_or("");
    while let Some((_, after)) = line
        .trim_start()
        .strip_prefix("/*")
        .and_then(|rest| rest.split_once("*/"))
    {
        line = after;
    }
    // Markup inside `[` also starts a line.
    let opens = line.ends_with('[') && !line.ends_with("\\[");
    let mut line = if opens {
        String::new()
    } else {
        line.trim_start().to_owned()
    };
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

fn comments(source: &Source) -> Vec<String> {
    fn walk(node: &LinkedNode, out: &mut Vec<String>) {
        if matches!(
            node.kind(),
            SyntaxKind::LineComment | SyntaxKind::BlockComment
        ) {
            out.push(node.get().full_text().to_string());
        }
        for child in node.children() {
            walk(&child, out);
        }
    }
    let mut out = Vec::new();
    walk(&LinkedNode::new(source.root()), &mut out);
    out
}

/// Whether the source has syntax errors.
fn broken(source: &Source) -> bool {
    !source.root().errors_and_warnings().0.is_empty()
}

/// Text and spacing that sit directly in markup.
pub(crate) fn is_prose(node: &LinkedNode) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::Text
            | SyntaxKind::Space
            | SyntaxKind::Parbreak
            | SyntaxKind::Linebreak
            | SyntaxKind::Escape
            | SyntaxKind::Shorthand
            | SyntaxKind::SmartQuote
            | SyntaxKind::Link
    ) && node.parent_kind().is_none_or(|k| k == SyntaxKind::Markup)
}

/// Every leaf that is not prose. A visual edit must leave this list unchanged.
fn protected(source: &Source) -> Vec<(SyntaxKind, String, Range<usize>)> {
    fn walk(node: &LinkedNode, out: &mut Vec<(SyntaxKind, String, Range<usize>)>) {
        if node.children().len() == 0 {
            if node.kind() == SyntaxKind::Semicolon {
                return;
            }
            // The space after a marker comes and goes with the text behind it.
            let spacing =
                node.kind() == SyntaxKind::Space && node.parent_kind().is_some_and(is_block);
            // Empty markup and error nodes have no text of their own.
            let empty = node.kind() == SyntaxKind::Markup && node.leaf_text().is_empty();
            if !spacing && !is_prose(node) && !empty {
                out.push((node.kind(), node.leaf_text().to_string(), node.range()));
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

fn is_block(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::Heading | SyntaxKind::ListItem | SyntaxKind::EnumItem
    )
}

/// Marker and following space of every heading and list item.
fn markers(root: &LinkedNode) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if is_block(root.kind())
        && let Some(marker) = root.children().next()
    {
        let space = root
            .children()
            .nth(1)
            .filter(|n| n.kind() == SyntaxKind::Space);
        out.push(marker.range().start..space.map_or(marker.range().end, |s| s.range().end));
    }
    for child in root.children() {
        out.extend(markers(&child));
    }
    out
}

fn has_code(node: &LinkedNode) -> bool {
    node.kind() == SyntaxKind::Hash || node.children().any(|child| has_code(&child))
}

/// Finds what an erase removes, and the delimiters of formatting that survives
/// it with the function form that could replace each.
fn collect(
    node: &LinkedNode,
    range: &Range<usize>,
    removed: &mut Vec<Range<usize>>,
    wrappers: &mut Vec<(Range<usize>, &'static str)>,
) {
    let own = node.range();
    if own.end <= range.start || own.start >= range.end {
        return;
    }
    let covers = |r: &Range<usize>| range.start <= r.start && r.end <= range.end;
    let kind = node.kind();
    let format = matches!(kind, SyntaxKind::Strong | SyntaxKind::Emph);
    let element = format
        || is_block(kind)
        || matches!(
            kind,
            SyntaxKind::Raw | SyntaxKind::Equation | SyntaxKind::Ref
        );
    // Formatting with all of its content selected goes with it.
    let emptied = format
        && node
            .children()
            .any(|c| c.kind() == SyntaxKind::Markup && covers(&c.range()));
    // A selected data field goes as a whole, with its `#`.
    if kind == SyntaxKind::FuncCall
        && {
            let call = format!("#{}", node.get().full_text());
            data::parse(&call).is_some() || code::parse(&call).is_some()
        }
        && range.start < own.start
        && own.end <= range.end
    {
        // And the `;` that kept it apart from what follows.
        let end = node
            .next_sibling_with_trivia()
            .filter(|n| n.kind() == SyntaxKind::Semicolon)
            .map_or(own.end, |n| n.range().end);
        removed.push(own.start - 1..end);
        return;
    }
    if element && (covers(&own) || emptied) && !has_code(node) {
        removed.push(own);
        return;
    }
    if format {
        let open = if kind == SyntaxKind::Strong {
            "#strong["
        } else {
            "#emph["
        };
        wrappers.push((own.start..own.start + 1, open));
        wrappers.push((own.end - 1..own.end, "]"));
    }
    if is_block(kind) && range.start <= own.start {
        removed.extend(markers(node).into_iter().take(1));
    }
    if node.children().len() == 0 {
        // The line break that ends a comment has to stay.
        let ends_comment = kind == SyntaxKind::Space
            && node
                .prev_sibling_with_trivia()
                .is_some_and(|p| p.kind() == SyntaxKind::LineComment);
        if is_prose(node) && !ends_comment {
            removed.push(if kind == SyntaxKind::Text {
                own.start.max(range.start)..own.end.min(range.end)
            } else {
                own
            });
        }
        return;
    }
    for child in node.children() {
        collect(&child, range, removed, wrappers);
    }
}
