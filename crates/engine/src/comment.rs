//! Review comments, kept in the source as block comments around the words they
//! are about. Typst never prints them.
//!
//! `/*comment:1 {…}*/words/*end:1*/`

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, EditError};
use crate::fragment::fragment;
use crate::table;
use crate::track;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub author: String,
    /// `2026-01-31`.
    pub date: String,
    pub text: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Thread {
    #[serde(flatten)]
    first: Message,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    replies: Vec<Message>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: u32,
    /// The words commented on, without the markers. Empty for a comment on a
    /// spot.
    pub from: usize,
    pub to: usize,
    /// Those words as printed.
    pub quote: String,
    pub author: String,
    pub date: String,
    pub text: String,
    pub replies: Vec<Message>,
    pub resolved: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum CommentOp {
    Add {
        from: usize,
        to: usize,
        #[serde(flatten)]
        message: Message,
    },
    Reply {
        id: u32,
        #[serde(flatten)]
        message: Message,
    },
    /// Changes the words of the comment, or of one of its replies.
    Change {
        id: u32,
        reply: Option<usize>,
        text: String,
    },
    Resolve {
        id: u32,
        resolved: bool,
    },
    /// Removes the comment with its replies, or one reply.
    Delete {
        id: u32,
        reply: Option<usize>,
    },
}

enum Marker {
    Start(u32, Thread),
    End(u32),
}

fn read(source: &str) -> Option<Marker> {
    let body = source.strip_prefix("/*")?.strip_suffix("*/")?;
    if let Some(id) = body.strip_prefix("end:") {
        return Some(Marker::End(id.parse().ok()?));
    }
    let (id, json) = body.strip_prefix("comment:")?.split_once(' ')?;
    Some(Marker::Start(
        id.parse().ok()?,
        serde_json::from_str(json).ok()?,
    ))
}

fn start_marker(id: u32, thread: &Thread) -> String {
    // Without `*`, nothing inside can open or close a block comment.
    let json = serde_json::to_string(thread)
        .expect("strings and booleans")
        .replace('*', "\\u002a");
    format!("/*comment:{id} {json}*/")
}

fn end_marker(id: u32) -> String {
    format!("/*end:{id}*/")
}

/// Every marker of this module, in order.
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
    thread: Thread,
    start: Range<usize>,
    end: Option<Range<usize>>,
}

fn threads(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for (range, marker) in markers(text) {
        match marker {
            Marker::Start(id, thread) => out.push(Found {
                id,
                thread,
                start: range,
                end: None,
            }),
            Marker::End(id) => {
                if let Some(open) = out.iter_mut().find(|f| f.id == id && f.end.is_none()) {
                    open.end = Some(range);
                }
            }
        }
    }
    out
}

pub fn comments(text: &str) -> Vec<Comment> {
    threads(text)
        .into_iter()
        .map(|found| {
            let from = found.start.end;
            let to = found.end.map_or(from, |e| e.start);
            let words: Vec<String> = fragment(text, from, to)
                .iter()
                .map(|b| b.runs.iter().map(|r| r.text.as_str()).collect())
                .collect();
            let Thread {
                first,
                replies,
                resolved,
            } = found.thread;
            Comment {
                id: found.id,
                from,
                to,
                quote: words.join(" ").trim().to_owned(),
                author: first.author,
                date: first.date,
                text: first.text,
                replies,
                resolved,
            }
        })
        .collect()
}

/// The source with all review data taken out, for passing on. Tracked changes
/// stand as accepted.
pub fn without_comments(text: &str) -> String {
    let mut ranges: Vec<_> = markers(text).into_iter().map(|m| m.0).collect();
    ranges.extend(track::marker_ranges(text));
    ranges.sort_by_key(|r| r.start);
    let mut out = text.to_owned();
    for range in ranges.into_iter().rev() {
        // A line that held only the marker goes with it.
        let line = out[..range.start].rfind('\n').map_or(0, |i| i + 1);
        let rest = &out[range.end..];
        let gap = rest.len() - rest.trim_start_matches('\r').len();
        if line == range.start
            && rest[gap..].starts_with('\n')
            && &out[range.clone()] == "/*track*/"
        {
            out.replace_range(range.start..range.end + gap + 1, "");
        } else {
            out.replace_range(range, "");
        }
    }
    out
}

fn ours(comment: &str) -> bool {
    read(comment).is_some() || track::is_marker(comment)
}

/// Where the review marker ending at `at` begins.
pub(crate) fn marker_before(text: &str, at: usize) -> Option<usize> {
    if !text.get(..at)?.ends_with("*/") {
        return None;
    }
    let mut start = at;
    // The innermost `/*` that makes a whole marker.
    while let Some(found) = text[..start].rfind("/*") {
        start = found;
        if ours(&text[start..at]) {
            return Some(start);
        }
    }
    None
}

/// Where the review marker starting at `at` ends.
pub(crate) fn marker_after(text: &str, at: usize) -> Option<usize> {
    let rest = text.get(at..)?.strip_prefix("/*")?;
    let end = at + 2 + rest.find("*/")? + 2;
    ours(&text[at..end]).then_some(end)
}

impl Document {
    /// Returns where the caret now is.
    pub fn comment(&mut self, op: &CommentOp, cursor: usize) -> Result<usize, EditError> {
        let said = |m: &Message| !m.text.trim().is_empty() && !m.author.trim().is_empty();
        match op {
            CommentOp::Add { from, to, message } => {
                if !said(message) {
                    return Err(EditError::Protected);
                }
                self.add_comment(*from, *to, message, cursor)
            }
            CommentOp::Reply { id, message } => {
                if !said(message) {
                    return Err(EditError::Protected);
                }
                self.change_thread(*id, cursor, |t| {
                    t.replies.push(message.clone());
                    Some(())
                })
            }
            CommentOp::Change { id, reply, text } => {
                if text.trim().is_empty() {
                    return Err(EditError::Protected);
                }
                self.change_thread(*id, cursor, |t| {
                    let message = match reply {
                        Some(at) => t.replies.get_mut(*at)?,
                        None => &mut t.first,
                    };
                    message.text = text.clone();
                    Some(())
                })
            }
            CommentOp::Resolve { id, resolved } => self.change_thread(*id, cursor, |t| {
                t.resolved = *resolved;
                Some(())
            }),
            CommentOp::Delete {
                id,
                reply: Some(at),
            } => self.change_thread(*id, cursor, |t| {
                (*at < t.replies.len()).then(|| {
                    t.replies.remove(*at);
                })
            }),
            CommentOp::Delete { id, reply: None } => self.delete_comment(*id, cursor),
        }
    }

    fn add_comment(
        &mut self,
        from: usize,
        to: usize,
        message: &Message,
        cursor: usize,
    ) -> Result<usize, EditError> {
        self.check(from)?;
        self.check(to)?;
        if from > to || table::splits(self.text(), from, to) {
            return Err(EditError::Protected);
        }
        // A heading or list marker has to stay at the start of its line.
        let from = self.marker_after(from).unwrap_or(from);
        let to = to.max(from);
        let id = threads(self.text()).iter().map(|f| f.id).max().unwrap_or(0) + 1;
        let thread = Thread {
            first: message.clone(),
            ..Thread::default()
        };
        let start = start_marker(id, &thread);
        let written = format!("{start}{}{}", &self.text()[from..to], end_marker(id));
        let added = written.len() - (to - from);
        let after = match cursor {
            c if c >= to => c + added,
            c if c > from => c + start.len(),
            c => c,
        };
        self.insert_markers(from..to, written, cursor, after)?;
        Ok(after)
    }

    fn change_thread(
        &mut self,
        id: u32,
        cursor: usize,
        change: impl FnOnce(&mut Thread) -> Option<()>,
    ) -> Result<usize, EditError> {
        let mut found = threads(self.text())
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(EditError::Protected)?;
        change(&mut found.thread).ok_or(EditError::Protected)?;
        let written = start_marker(id, &found.thread);
        let range = found.start;
        let after = if cursor >= range.end {
            cursor - range.len() + written.len()
        } else {
            cursor.min(range.start)
        };
        if self.text()[range.clone()] != written {
            self.splice(range, written, cursor, after)?;
        }
        Ok(after)
    }

    fn delete_comment(&mut self, id: u32, mut cursor: usize) -> Result<usize, EditError> {
        let found = threads(self.text())
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(EditError::Protected)?;
        let steps = self.undo_steps();
        // The later one first, so that the earlier keeps its place.
        for range in found.end.into_iter().chain([found.start]) {
            let after = if cursor >= range.end {
                cursor - range.len()
            } else {
                cursor.min(range.start)
            };
            self.splice(range, String::new(), cursor, after)?;
            cursor = after;
        }
        self.join_from(steps);
        Ok(cursor)
    }
}
