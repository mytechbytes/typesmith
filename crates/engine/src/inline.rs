//! Things that sit in a line of text: links, badges and printable indicators.
//! Each is written one way, so it is recognised by writing it again and
//! comparing.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, EditError};
use crate::header;
use crate::picture::{measure, quoted};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InlineKind {
    #[default]
    Link,
    Badge,
    Checkbox,
    Radio,
    Progress,
    Status,
    Rating,
}

impl InlineKind {
    /// Holds text of its own.
    fn has_body(self) -> bool {
        matches!(self, InlineKind::Link | InlineKind::Badge)
    }

    /// Drawn on the page, so it can be clicked and selected as a whole.
    pub(crate) fn is_drawn(self) -> bool {
        use InlineKind::{Checkbox, Progress, Radio, Status};
        matches!(self, Checkbox | Radio | Progress | Status)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Inline {
    pub kind: InlineKind,
    pub url: Option<String>,
    /// `#rrggbb`.
    pub colour: Option<String>,
    /// Of a progress bar.
    pub width: Option<String>,
    pub checked: bool,
    /// Percent done, or stars given.
    pub value: u32,
    /// Stars to give.
    pub max: u32,
    #[serde(skip)]
    pub(crate) body: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum InlineOp {
    /// Puts one in place of `from..to`. A link or badge takes the selected text.
    Insert {
        from: usize,
        to: usize,
        name: InlineKind,
        url: Option<String>,
        text: Option<String>,
    },
    /// Changes the settings of the one that starts at `at`.
    Change { at: usize, item: Inline },
    /// Removes it, leaving its text behind if `keep` is set.
    Remove { at: usize, keep: bool },
}

const CHECKBOX: &str =
    "#box(width: 0.8em, height: 0.8em, stroke: 0.6pt, radius: 1pt, baseline: 0.05em)";
const TICK: &str = "[#place(center + horizon)[✓]]";
const RADIO: &str = "#box(circle(radius: 0.4em, stroke: 0.6pt, inset: 0pt)";
const DOT: &str = "[#place(center + horizon, circle(radius: 0.22em, fill: black))]";
const BASELINE: &str = ", baseline: 0.05em)";
const BADGE: [&str; 2] = [
    "#box(fill: rgb(\"",
    "\"), inset: (x: 4pt), outset: (y: 3pt), radius: 3pt)[",
];
const PROGRESS: [&str; 4] = [
    "#box(width: ",
    ", height: 0.6em, stroke: 0.6pt, radius: 2pt, clip: true)[#place(left + top, rect(width: ",
    "%, height: 100%, fill: rgb(\"",
    "\")))]",
];
const STATUS: [&str; 2] = ["#box(circle(radius: 0.35em, fill: rgb(\"", "\"))"];
const RATING: [&str; 2] = ["#box(text(fill: rgb(\"", "\"))["];

fn write(item: &Inline) -> String {
    let colour = item.colour.as_deref().unwrap_or("#000000");
    let body = &item.body;
    match item.kind {
        InlineKind::Link => {
            let url = quoted(item.url.as_deref().unwrap_or_default());
            format!("#link({url})[{body}]")
        }
        InlineKind::Badge => format!("{}{colour}{}{body}]", BADGE[0], BADGE[1]),
        InlineKind::Checkbox => {
            format!("{CHECKBOX}{}", if item.checked { TICK } else { "" })
        }
        InlineKind::Radio => {
            let dot = if item.checked { DOT } else { "" };
            format!("{RADIO}{dot}{BASELINE}")
        }
        InlineKind::Progress => format!(
            "{}{}{}{}{}{colour}{}",
            PROGRESS[0],
            item.width.as_deref().unwrap_or("4cm"),
            PROGRESS[1],
            item.value,
            PROGRESS[2],
            PROGRESS[3]
        ),
        InlineKind::Status => format!("{}{colour}{}{BASELINE}", STATUS[0], STATUS[1]),
        InlineKind::Rating => format!(
            "{}{colour}{}{}{}])",
            RATING[0],
            RATING[1],
            "★".repeat(item.value as usize),
            "☆".repeat(item.max.saturating_sub(item.value) as usize)
        ),
    }
}

fn valid(item: &Inline) -> bool {
    let colour = item.colour.as_deref().is_none_or(|c| {
        c.strip_prefix('#')
            .is_some_and(|d| d.len() == 6 && d.chars().all(|d| d.is_ascii_hexdigit()))
    });
    colour
        && match item.kind {
            InlineKind::Link => item.url.as_deref().is_some_and(|u| !u.trim().is_empty()),
            InlineKind::Progress => {
                item.value <= 100 && measure(&item.width, &["cm", "mm", "in", "pt", "%"], false)
            }
            InlineKind::Rating => (1..=10).contains(&item.max) && item.value <= item.max,
            _ => true,
        }
}

/// Reads one from exactly its own source.
fn parse(text: &str) -> Option<Inline> {
    let mut item = Inline::default();
    let owned = |v: &str| Some(v.to_owned());
    if let Some(rest) = text.strip_prefix("#link(\"") {
        let (url, body) = rest.split_once("\")[")?;
        item.url = Some(url.replace("\\\"", "\"").replace("\\\\", "\\"));
        item.body = body.strip_suffix(']')?.to_owned();
    } else if let Some(rest) = text.strip_prefix(BADGE[0]) {
        let (colour, body) = rest.split_once(BADGE[1])?;
        item.kind = InlineKind::Badge;
        item.colour = owned(colour);
        item.body = body.strip_suffix(']')?.to_owned();
    } else if let Some(rest) = text.strip_prefix(CHECKBOX) {
        item.kind = InlineKind::Checkbox;
        item.checked = rest == TICK;
    } else if let Some(rest) = text.strip_prefix(RADIO) {
        item.kind = InlineKind::Radio;
        item.checked = rest.starts_with(DOT);
    } else if let Some(rest) = text.strip_prefix(PROGRESS[0]) {
        let (width, rest) = rest.split_once(PROGRESS[1])?;
        let (value, rest) = rest.split_once(PROGRESS[2])?;
        item.kind = InlineKind::Progress;
        item.width = owned(width);
        item.value = value.parse().ok()?;
        item.colour = owned(rest.strip_suffix(PROGRESS[3])?);
    } else if let Some(rest) = text.strip_prefix(STATUS[0]) {
        item.kind = InlineKind::Status;
        item.colour = owned(rest.split_once(STATUS[1])?.0);
    } else {
        let (colour, stars) = text.strip_prefix(RATING[0])?.split_once(RATING[1])?;
        let stars = stars.strip_suffix("])")?;
        item.kind = InlineKind::Rating;
        item.colour = owned(colour);
        item.value = stars.chars().filter(|c| *c == '★').count() as u32;
        item.max = stars.chars().count() as u32;
    }
    (valid(&item) && write(&item) == text).then_some(item)
}

pub(crate) struct Found {
    pub range: Range<usize>,
    pub item: Inline,
}

impl Found {
    /// Where the text of a link or badge is.
    fn body(&self) -> Option<Range<usize>> {
        let end = self.range.end.checked_sub(1)?;
        let start = end.checked_sub(self.item.body.len())?;
        self.item.kind.has_body().then_some(start..end)
    }
}

/// Every one in the text, outer ones first.
pub(crate) fn all(text: &str) -> Vec<Found> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<Found>) {
        if node.kind() == SyntaxKind::FuncCall
            && let Some(start) = node.offset().checked_sub(1)
            && let Some(source) = text.get(start..node.range().end)
            && let Some(item) = parse(source)
        {
            out.push(Found {
                range: start..node.range().end,
                item,
            });
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    // Most documents have none, and this runs on every keystroke.
    if text.contains("#box(") || text.contains("#link(") {
        let source = Source::detached(text);
        walk(&LinkedNode::new(source.root()), text, &mut out);
    }
    out
}

/// The one the caret is in, or just after, with its source range.
pub fn inline_at(text: &str, at: usize) -> Option<(usize, usize, Inline)> {
    let mut found = all(text);
    let index = found
        .iter()
        .rposition(|f| match f.body() {
            Some(body) => body.start <= at && at <= body.end,
            None => f.range.start < at && at <= f.range.end,
        })
        .or_else(|| found.iter().position(|f| f.range.end == at))?;
    let f = found.swap_remove(index);
    Some((f.range.start, f.range.end, f.item))
}

impl Document {
    /// Inserts, changes or removes one. Returns what to select.
    pub fn inline(&mut self, op: &InlineOp) -> Result<(usize, usize), EditError> {
        match op {
            InlineOp::Insert {
                from,
                to,
                name,
                url,
                text,
            } => {
                let (mut from, to) = (*from, *to);
                if from > to || self.text().get(from..to).is_none() {
                    return Err(EditError::InvalidOffset);
                }
                // An indicator still selected is followed, not wrapped as text.
                let selected = &self.text()[from..to];
                if parse(selected).is_some_and(|item| !item.kind.has_body()) {
                    from = to;
                }
                if let Some(region) = header::region_at(self.text(), from, to) {
                    let start = region.start;
                    let inner = InlineOp::Insert {
                        from: from - start,
                        to: to - start,
                        name: *name,
                        url: url.clone(),
                        text: text.clone(),
                    };
                    return self
                        .within(region, to, false, |sub| {
                            let (a, b) = sub.inline(&inner)?;
                            Ok(((a, b), b))
                        })
                        .map(|(a, b)| (a + start, b + start));
                }
                let mut item = Inline {
                    kind: *name,
                    url: url.clone(),
                    colour: Some(
                        match name {
                            InlineKind::Badge => "#e0e7ff",
                            InlineKind::Progress => "#2563eb",
                            InlineKind::Status => "#16a34a",
                            InlineKind::Rating => "#f59e0b",
                            _ => "#000000",
                        }
                        .into(),
                    ),
                    ..Inline::default()
                };
                match name {
                    InlineKind::Progress => (item.width, item.value) = (Some("4cm".into()), 50),
                    InlineKind::Rating => (item.value, item.max) = (3, 5),
                    InlineKind::Link | InlineKind::Badge => {
                        let fallback = match name {
                            InlineKind::Badge => "Badge",
                            _ => url.as_deref().unwrap_or_default(),
                        };
                        // Selected source is kept as it is; typed text is escaped.
                        item.body = if from < to {
                            self.text()[from..to].to_owned()
                        } else {
                            escape(
                                text.as_deref()
                                    .filter(|t| !t.is_empty())
                                    .unwrap_or(fallback),
                            )
                        };
                    }
                    _ => {}
                }
                if !valid(&item) {
                    return Err(EditError::Protected);
                }
                let mut written = write(&item);
                if parse(&written).is_none() {
                    return Err(EditError::Protected);
                }
                let end = from + written.len();
                // What follows must not be read as part of the expression.
                let joins = |c: char| c.is_alphanumeric() || "_-.([".contains(c);
                if self.text()[to..].starts_with(joins) {
                    written.push(';');
                }
                let selected = match name {
                    // The placeholder is selected so that typing replaces it.
                    InlineKind::Badge => (end - 1 - item.body.len(), end - 1),
                    // A rating is text, so selecting it would let typing replace it.
                    InlineKind::Link | InlineKind::Rating => (end, end),
                    _ => (from, end),
                };
                self.splice(from..to, written, to, selected.1)?;
                Ok(selected)
            }
            InlineOp::Change { at, item } => {
                let found = self.inline_from(*at)?;
                let mut next = item.clone();
                next.body = found.item.body;
                if next.kind != found.item.kind || !valid(&next) {
                    return Err(EditError::Protected);
                }
                let written = write(&next);
                if parse(&written).is_none() {
                    return Err(EditError::Protected);
                }
                let start = found.range.start;
                let end = start + written.len();
                self.splice(found.range, written, *at, end)?;
                Ok(match next.kind {
                    InlineKind::Link | InlineKind::Badge => (end - 1, end - 1),
                    InlineKind::Rating => (end, end),
                    _ => (start, end),
                })
            }
            InlineOp::Remove { at, keep } => {
                let found = self.inline_from(*at)?;
                let mut range = found.range;
                if self.text()[range.end..].starts_with(';') {
                    range.end += 1;
                }
                let kept = if *keep {
                    found.item.body
                } else {
                    String::new()
                };
                let cursor = range.start + kept.len();
                self.splice(range, kept, cursor, cursor)?;
                Ok((cursor, cursor))
            }
        }
    }

    fn inline_from(&self, at: usize) -> Result<Found, EditError> {
        all(self.text())
            .into_iter()
            .find(|f| f.range.start == at)
            .ok_or(EditError::Protected)
    }

    /// Backspace that takes a whole indicator: just after one without text, or
    /// inside a link or badge that has none left.
    pub(crate) fn backspace_inline(&mut self, at: usize) -> Option<Result<usize, EditError>> {
        let start = all(self.text())
            .into_iter()
            .find(|f| match f.body() {
                Some(body) => body == (at..at),
                None => {
                    f.range.end == at
                        || f.range.end + 1 == at && self.text()[f.range.end..].starts_with(';')
                }
            })?
            .range
            .start;
        let op = InlineOp::Remove {
            at: start,
            keep: false,
        };
        Some(self.inline(&op).map(|(cursor, _)| cursor))
    }
}

/// Markup that prints exactly `text`.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if "\\#$*_`<>@[]=+-/~".contains(c) {
            out.push('\\');
        }
        out.push(if c == '\n' { ' ' } else { c });
    }
    out
}
