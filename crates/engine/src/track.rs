//! Tracked changes, kept in the source as block comments so that the printed
//! page is always the text with every change accepted.
//!
//! `/*ins:1 {…}*/new words/*ins-end:1*/` and `/*del:2 {…,"text":"old"}*/`.
//! `/*track*/` says that further text edits are to be tracked.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, Edit, EditError};
use crate::fragment::fragment;

const SWITCH: &str = "/*track*/";

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Note {
    author: String,
    date: String,
    /// The source a deletion took out.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    text: String,
}

enum Marker {
    Switch,
    Inserted(u32, Note),
    InsertEnd(u32),
    Deleted(u32, Note),
}

fn read(source: &str) -> Option<Marker> {
    let body = source.strip_prefix("/*")?.strip_suffix("*/")?;
    if body == "track" {
        return Some(Marker::Switch);
    }
    if let Some(id) = body.strip_prefix("ins-end:") {
        return Some(Marker::InsertEnd(id.parse().ok()?));
    }
    let (kind, rest) = body.split_once(':')?;
    let (id, json) = rest.split_once(' ')?;
    let (id, note) = (id.parse().ok()?, serde_json::from_str(json).ok()?);
    match kind {
        "ins" => Some(Marker::Inserted(id, note)),
        "del" => Some(Marker::Deleted(id, note)),
        _ => None,
    }
}

fn write(kind: &str, id: u32, note: &Note) -> String {
    // Without `*`, nothing inside can open or close a block comment.
    let json = serde_json::to_string(note)
        .expect("strings")
        .replace('*', "\\u002a");
    format!("/*{kind}:{id} {json}*/")
}

fn markers(text: &str) -> Vec<(Range<usize>, Marker)> {
    fn walk(node: &LinkedNode, out: &mut Vec<(Range<usize>, Marker)>) {
        if node.kind() == SyntaxKind::BlockComment
            && let Some(marker) = read(node.leaf_text())
        {
            out.push((node.range(), marker));
        }
        for child in node.children() {
            walk(&child, out);
        }
    }
    if !text.contains("/*") {
        return Vec::new();
    }
    let mut out = Vec::new();
    walk(&LinkedNode::new(Source::detached(text).root()), &mut out);
    out
}

struct Found {
    id: u32,
    note: Note,
    /// The marker, or the one that opens an insertion.
    start: Range<usize>,
    /// The closing marker of an insertion; `None` for a deletion.
    end: Option<Range<usize>>,
}

fn changes_in(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut open: Vec<(u32, Note, Range<usize>)> = Vec::new();
    for (range, marker) in markers(text) {
        match marker {
            Marker::Switch => {}
            Marker::Inserted(id, note) => open.push((id, note, range)),
            Marker::InsertEnd(id) => {
                if let Some(at) = open.iter().position(|o| o.0 == id) {
                    let (id, note, start) = open.remove(at);
                    out.push(Found {
                        id,
                        note,
                        start,
                        end: Some(range),
                    });
                }
            }
            Marker::Deleted(id, note) => out.push(Found {
                id,
                note,
                start: range,
                end: None,
            }),
        }
    }
    out.sort_by_key(|f| f.start.start);
    out
}

/// The highest number in use, including in text that was deleted.
fn last_id(text: &str) -> u32 {
    markers(text)
        .into_iter()
        .map(|(_, marker)| match marker {
            Marker::Switch => 0,
            Marker::InsertEnd(id) | Marker::Inserted(id, _) => id,
            Marker::Deleted(id, note) => id.max(last_id(&note.text)),
        })
        .max()
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tracked {
    pub id: u32,
    pub deletion: bool,
    /// The new words; for a deletion both are its spot.
    pub from: usize,
    pub to: usize,
    /// The words added or taken out, as printed.
    pub words: String,
    pub author: String,
    pub date: String,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Tracking {
    pub on: bool,
    pub changes: Vec<Tracked>,
}

fn printed(source: &str, from: usize, to: usize) -> String {
    fragment(source, from, to)
        .iter()
        .map(|b| b.runs.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn tracking(text: &str) -> Tracking {
    let on = markers(text).iter().any(|m| matches!(m.1, Marker::Switch));
    let changes = changes_in(text)
        .into_iter()
        .map(|found| {
            let (from, to, words) = match &found.end {
                Some(end) => (
                    found.start.end,
                    end.start,
                    printed(text, found.start.end, end.start),
                ),
                None => {
                    let old = &found.note.text;
                    (
                        found.start.start,
                        found.start.start,
                        printed(old, 0, old.len()),
                    )
                }
            };
            Tracked {
                id: found.id,
                deletion: found.end.is_none(),
                from,
                to,
                words,
                author: found.note.author,
                date: found.note.date,
            }
        })
        .collect();
    Tracking { on, changes }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum TrackOp {
    Switch {
        on: bool,
    },
    Accept {
        id: u32,
    },
    Reject {
        id: u32,
    },
    /// Every change, or every change by one author.
    AcceptAll {
        #[serde(default)]
        author: Option<String>,
    },
    RejectAll {
        #[serde(default)]
        author: Option<String>,
    },
}

/// Who is making changes, and when.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Reviewer {
    pub author: String,
    pub date: String,
}

impl Document {
    /// Returns where the caret now is.
    pub fn track(&mut self, op: TrackOp, cursor: usize) -> Result<usize, EditError> {
        match op {
            TrackOp::Switch { on } => self.switch(on, cursor),
            TrackOp::Accept { id } => self.resolve(id, true, cursor),
            TrackOp::Reject { id } => self.resolve(id, false, cursor),
            TrackOp::AcceptAll { ref author } | TrackOp::RejectAll { ref author } => {
                let accept = matches!(op, TrackOp::AcceptAll { .. });
                let steps = self.undo_steps();
                let mut cursor = cursor;
                // The newest first, as it may sit inside an older one.
                while let Some(id) = changes_in(self.text())
                    .iter()
                    .filter(|f| author.as_ref().is_none_or(|a| *a == f.note.author))
                    .map(|f| f.id)
                    .max()
                {
                    match self.resolve(id, accept, cursor) {
                        Ok(at) => cursor = at,
                        Err(error) => {
                            self.roll_back(steps);
                            return Err(error);
                        }
                    }
                }
                self.join_from(steps);
                Ok(cursor)
            }
        }
    }

    fn switch(&mut self, on: bool, cursor: usize) -> Result<usize, EditError> {
        let found = markers(self.text())
            .into_iter()
            .find(|m| matches!(m.1, Marker::Switch))
            .map(|m| m.0);
        match (found, on) {
            (None, true) => {
                let written = format!("{SWITCH}{}", self.line_ending());
                let after = cursor + written.len();
                self.splice(0..0, written, cursor, after)?;
                Ok(after)
            }
            (Some(mut range), false) => {
                let rest = &self.text()[range.end..];
                range.end += rest.len() - rest.strip_prefix('\r').unwrap_or(rest).len();
                range.end += usize::from(self.text()[range.end..].starts_with('\n'));
                let after = moved(cursor, &range, 0);
                self.splice(range, String::new(), cursor, after)?;
                Ok(after)
            }
            _ => Ok(cursor),
        }
    }

    fn resolve(&mut self, id: u32, accept: bool, cursor: usize) -> Result<usize, EditError> {
        let found = changes_in(self.text())
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(EditError::Protected)?;
        let steps = self.undo_steps();
        let mut cursor = cursor;
        let changes: Vec<(Range<usize>, String)> = match (found.end, accept) {
            // Last first, so that the earlier range keeps its place.
            (Some(end), true) => vec![(end, String::new()), (found.start, String::new())],
            (Some(end), false) => vec![(found.start.start..end.end, String::new())],
            (None, true) => vec![(found.start, String::new())],
            (None, false) => vec![(found.start, found.note.text)],
        };
        for (range, with) in changes {
            let after = moved(cursor, &range, with.len());
            if let Err(error) = self.splice(range, with, cursor, after) {
                self.roll_back(steps);
                return Err(error);
            }
            cursor = after;
        }
        self.join_from(steps);
        Ok(cursor)
    }

    /// Makes a text edit and records it as a change by `by`.
    pub(crate) fn apply_tracked(&mut self, edit: &Edit, by: &Reviewer) -> Result<usize, EditError> {
        // The edit is tried apart, to see what it changes.
        let mut trial = Document::new(self.text().to_owned());
        let cursor = trial.apply_plain(edit)?;
        let (old, new) = (self.text().to_owned(), trial.text().to_owned());
        if old == new {
            return Ok(cursor);
        }
        // What follows the caret was not changed, which settles where a
        // repeated letter went.
        let tail = common_suffix(&old, &new).min(new.len().saturating_sub(cursor));
        let tail = floor(&new, new.len() - tail);
        let tail = new.len() - tail;
        let head = common_prefix(&old[..old.len() - tail], &new[..new.len() - tail]);

        // Inside one's own insertion, there is nothing more to record.
        let own = changes_in(&old).into_iter().find(|f| {
            f.note.author == by.author
                && f.end
                    .as_ref()
                    .is_some_and(|end| f.start.end <= head && old.len() - tail <= end.start)
        });
        if let Some(own) = own {
            let emptied = own
                .end
                .is_some_and(|end| end.start - own.start.end + new.len() == old.len());
            let steps = self.undo_steps();
            let cursor = self.apply_plain(edit)?;
            if emptied {
                let cursor = self.resolve(own.id, true, cursor)?;
                self.join_from(steps);
                return Ok(cursor);
            }
            return Ok(cursor);
        }

        let forward = matches!(edit, Edit::Delete { .. });
        // Where the change splits something, more around it is recorded.
        let wider: [fn(char) -> bool; 2] = [char::is_whitespace, |c| c == '\n'];
        let mut spans = vec![(head, tail)];
        for stop in wider {
            let head = old[..head].rfind(stop).map_or(0, |i| i + 1);
            let from = old.len() - tail;
            let tail = old[from..].find(stop).map_or(0, |i| old.len() - from - i);
            spans.push((head, tail));
        }
        spans.push((0, 0));
        for (head, tail) in spans {
            if let Some((written, at)) = self.record(&old, &new, head, tail, cursor, forward, by)
                && self.replace_marked(&written, &new, cursor, at).is_ok()
            {
                return Ok(at);
            }
        }
        Err(EditError::Protected)
    }

    /// The new text with markers for `old[head..len - tail]` becoming the same
    /// part of `new`, and the caret in it.
    #[allow(clippy::too_many_arguments)]
    fn record(
        &self,
        old: &str,
        new: &str,
        mut head: usize,
        tail: usize,
        cursor: usize,
        forward: bool,
        by: &Reviewer,
    ) -> Option<(String, usize)> {
        let mut removed = old[head..old.len() - tail].to_owned();
        let added = &new[head..new.len() - tail];
        let mut before = new[..head].to_owned();
        let mut after = new[new.len() - tail..].to_owned();
        let mine = changes_in(old)
            .into_iter()
            .filter(|f| f.note.author == by.author)
            .collect::<Vec<_>>();
        let mut id = last_id(old) + 1;

        // Text added right after one's own insertion lengthens it.
        if removed.is_empty()
            && let Some(end) = mine
                .iter()
                .filter_map(|f| f.end.clone())
                .find(|end| end.end == head)
        {
            let marker = &old[end.clone()];
            let text = format!("{}{added}{marker}{after}", &old[..end.start]);
            return Some((text, end.start + added.len()));
        }

        // Deletions that touch become one.
        if added.is_empty() {
            let mut joined = None;
            for found in mine.iter().filter(|f| f.end.is_none()) {
                if found.start.end == head {
                    head = found.start.start;
                    before = new[..head].to_owned();
                    removed = format!("{}{removed}", found.note.text);
                    joined = Some(found.id);
                } else if found.start.start == old.len() - tail {
                    after = after[found.start.len()..].to_owned();
                    removed.push_str(&found.note.text);
                    joined = Some(found.id);
                }
            }
            id = joined.unwrap_or(id);
        }

        let note = |text: String| Note {
            author: by.author.clone(),
            date: by.date.clone(),
            text,
        };
        let mut marks = String::new();
        if !removed.is_empty() {
            marks = write("del", id, &note(removed));
            id += 1;
        }
        let at = if added.is_empty() {
            before.len() + if forward { marks.len() } else { 0 }
        } else {
            let open = write("ins", id, &note(String::new()));
            let inside = cursor.clamp(head, head + added.len()) - head;
            let at = before.len() + marks.len() + open.len() + inside;
            marks = format!("{marks}{open}{added}/*ins-end:{id}*/");
            at
        };
        Some((format!("{before}{marks}{after}"), at))
    }
}

/// Where an offset ends up when `range` becomes `len` bytes.
fn moved(at: usize, range: &Range<usize>, len: usize) -> usize {
    if at >= range.end {
        at - range.len() + len
    } else {
        at.min(range.start)
    }
}

fn floor(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

pub(crate) fn common_prefix(a: &str, b: &str) -> usize {
    a.char_indices()
        .zip(b.chars())
        .find(|((_, x), y)| x != y)
        .map_or_else(|| a.len().min(b.len()), |((i, _), _)| i)
}

pub(crate) fn common_suffix(a: &str, b: &str) -> usize {
    a.chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum()
}

/// Whether the comment is one of the Studio's review markers.
pub(crate) fn is_marker(comment: &str) -> bool {
    read(comment).is_some()
}

/// The review data of tracked changes, for a copy that leaves it out.
pub(crate) fn marker_ranges(text: &str) -> Vec<Range<usize>> {
    markers(text).into_iter().map(|m| m.0).collect()
}
