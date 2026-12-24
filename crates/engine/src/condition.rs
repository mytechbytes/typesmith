//! Conditions: cell colours, hidden rows, blocks shown only when a formula
//! comes to yes, and a watermark.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::data;
use crate::document::{Document, Edit, EditError};
use crate::header;
use crate::picture::quoted;

const WHEN: &str = "dc-when(";
const ONLY: &str = "dc-only(";
const WATERMARK: &str = "#set page(background: ";

/// The test written for a formula, `None` if it is not one.
pub(crate) fn test(formula: &str) -> Option<String> {
    let compiled = data::compiled(formula)?;
    Some(format!("{WHEN}{}, {compiled})", quoted(formula)))
}

/// The formula of a test at the start of `text`, and the test's length.
pub(crate) fn read_test(text: &str) -> Option<(String, usize)> {
    let rest = text.strip_prefix(WHEN)?;
    let source = Source::detached(format!("#{WHEN}{rest}"));
    let call = LinkedNode::new(source.root())
        .children()
        .find(|c| c.kind() == SyntaxKind::FuncCall)?;
    let formula = call
        .children()
        .find(|c| c.kind() == SyntaxKind::Args)?
        .children()
        .find_map(|c| c.get().cast::<ast::Str>())?
        .get()
        .to_string();
    let written = test(&formula)?;
    text.starts_with(&written)
        .then_some((formula, written.len()))
}

/// A part of the document shown only when its condition holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Condition {
    pub from: usize,
    pub to: usize,
    pub when: String,
    /// How its contents begin, to tell one from another.
    pub preview: String,
}

struct Block {
    range: Range<usize>,
    /// Inside the brackets, less the line breaks next to them.
    inner: Range<usize>,
    when: String,
}

fn blocks(text: &str) -> Vec<Block> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<Block>) {
        if node.kind() == SyntaxKind::FuncCall
            && text[node.range()].starts_with(ONLY)
            && let Some(start) = node.offset().checked_sub(1)
            && text.as_bytes()[start] == b'#'
            && let Some(block) = block(start..node.range().end, text)
        {
            out.push(block);
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    if text.contains("#dc-only(") {
        let source = Source::detached(text);
        walk(&LinkedNode::new(source.root()), text, &mut out);
    }
    out
}

fn block(range: Range<usize>, text: &str) -> Option<Block> {
    let written = &text[range.clone()];
    let rest = written.strip_prefix('#')?.strip_prefix(ONLY)?;
    let (when, used) = read_test(rest)?;
    let body = rest[used..].strip_prefix(")[")?.strip_suffix(']')?;
    let mut start = range.end - 1 - body.len();
    let mut end = range.end - 1;
    for eol in ["\r\n", "\n"] {
        if text[start..end].starts_with(eol) {
            start += eol.len();
            break;
        }
    }
    for eol in ["\r\n", "\n"] {
        if text[start..end].ends_with(eol) {
            end -= eol.len();
            break;
        }
    }
    Some(Block {
        range,
        inner: start..end,
        when,
    })
}

/// The contents of each conditional block, which are edited like a document.
pub(crate) fn contents(text: &str) -> Vec<Range<usize>> {
    blocks(text).into_iter().map(|b| b.inner).collect()
}

pub fn conditions(text: &str) -> Vec<Condition> {
    blocks(text)
        .into_iter()
        .map(|b| Condition {
            from: b.range.start,
            to: b.range.end,
            preview: text[b.inner].chars().take(40).collect(),
            when: b.when,
        })
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum BlockOp {
    /// Shows the paragraphs holding `from..to` only when `when` holds.
    Add {
        from: usize,
        to: usize,
        when: String,
        file: String,
    },
    Change {
        at: usize,
        when: String,
    },
    Remove {
        at: usize,
    },
}

/// Whole paragraphs around `from..to`, if they are only content.
fn paragraphs(text: &str, from: usize, to: usize) -> Option<Range<usize>> {
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let nodes: Vec<_> = root.children().collect();
    let breaks = |n: &LinkedNode| n.kind() == SyntaxKind::Parbreak;
    let start = nodes
        .iter()
        .filter(|n| breaks(n) && n.range().end <= from)
        .map(|n| n.range().end)
        .next_back()
        .unwrap_or(0);
    let end = nodes
        .iter()
        .find(|n| breaks(n) && n.offset() >= to)
        .map_or(text.len(), |n| n.offset());
    let inside: Vec<_> = nodes
        .iter()
        .filter(|n| n.offset() >= start && n.range().end <= end)
        .collect();
    let whole = inside.iter().all(|n| {
        !matches!(
            n.kind(),
            SyntaxKind::SetRule
                | SyntaxKind::ShowRule
                | SyntaxKind::LetBinding
                | SyntaxKind::ModuleImport
                | SyntaxKind::LineComment
                | SyntaxKind::BlockComment
        )
    });
    // Nothing may be cut in two.
    let cut = nodes.iter().any(|n| {
        let r = n.range();
        !breaks(n) && (r.start < start && r.end > start || r.start < end && r.end > end)
    });
    let trimmed = text[start..end].trim_end().len();
    (whole && !cut && !text[start..end].trim().is_empty()).then(|| start..start + trimmed)
}

impl Document {
    pub fn condition(&mut self, op: &BlockOp) -> Result<(usize, usize), EditError> {
        let steps = self.undo_steps();
        let result = self.condition_steps(op);
        match result {
            Ok(_) => self.join_from(steps),
            Err(_) => self.roll_back(steps),
        }
        result
    }

    fn condition_steps(&mut self, op: &BlockOp) -> Result<(usize, usize), EditError> {
        match op {
            BlockOp::Add {
                from,
                to,
                when,
                file,
            } => {
                let (from, to) = ((*from).min(*to), (*from).max(*to));
                if self.text().get(from..to).is_none() {
                    return Err(EditError::InvalidOffset);
                }
                let written = test(when.trim()).ok_or(EditError::Protected)?;
                // The functions belong to the body of the document.
                if header::regions(self.text())
                    .iter()
                    .any(|r| r.from <= to && from <= r.to)
                {
                    return Err(EditError::Protected);
                }
                let range = paragraphs(self.text(), from, to).ok_or(EditError::Protected)?;
                let eol = self.line_ending();
                let body = &self.text()[range.clone()];
                let block = format!("#{ONLY}{written})[{eol}{body}{eol}]");
                let cursor = range.start + block.len() - 1 - eol.len();
                self.splice(range, block, from, cursor)?;
                let cursor = self.ensure_data(cursor, file)?;
                Ok((cursor, cursor))
            }
            BlockOp::Change { at, when } => {
                let found = self.block_from(*at)?;
                let written = test(when.trim()).ok_or(EditError::Protected)?;
                let old = test(&found.when).ok_or(EditError::Protected)?;
                let start = found.range.start + 1 + ONLY.len();
                let end = start + written.len();
                self.splice(start..start + old.len(), written, *at, end)?;
                Ok((end, end))
            }
            BlockOp::Remove { at } => {
                let found = self.block_from(*at)?;
                let body = self.text()[found.inner].to_owned();
                let end = found.range.start + body.len();
                self.splice(found.range, body, *at, end)?;
                Ok((end, end))
            }
        }
    }

    fn block_from(&self, at: usize) -> Result<Block, EditError> {
        blocks(self.text())
            .into_iter()
            .find(|b| b.range.start == at)
            .ok_or(EditError::Protected)
    }

    /// Sets or removes the text across the back of every page.
    pub fn set_watermark(
        &mut self,
        wanted: Option<&Watermark>,
        file: &str,
    ) -> Result<(), EditError> {
        let steps = self.undo_steps();
        let result = self.watermark_steps(wanted, file);
        match result {
            Ok(_) => self.join_from(steps),
            Err(_) => self.roll_back(steps),
        }
        result
    }

    fn watermark_steps(&mut self, wanted: Option<&Watermark>, file: &str) -> Result<(), EditError> {
        let eol = self.line_ending();
        let line = match wanted {
            Some(mark) => {
                if mark.text.trim().is_empty() || mark.text.contains(['\r', '\n']) {
                    return Err(EditError::Protected);
                }
                let when = match &mark.when {
                    Some(when) => Some(test(when.trim()).ok_or(EditError::Protected)?),
                    None => None,
                };
                Some(watermark_line(&mark.text, when.as_deref()))
            }
            None => None,
        };
        if let Some((range, _)) = find_watermark(self.text()) {
            let end = self.text()[range.end..]
                .find('\n')
                .map_or(range.end, |i| range.end + i + 1);
            let at = range.start;
            self.splice(range.start..end, String::new(), at, at)?;
        }
        let Some(line) = line else { return Ok(()) };
        if wanted.is_some_and(|m| m.when.is_some()) {
            self.ensure_data(0, file)?;
        }
        let at = header::insertion(self.text());
        let lead = if at > 0 && !self.text()[..at].ends_with('\n') {
            eol
        } else {
            ""
        };
        let written = format!("{lead}{line}{eol}");
        self.apply(&Edit::Insert {
            at: 0,
            text: String::new(),
        })?;
        self.splice(at..at, written, at, at)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watermark {
    pub text: String,
    pub when: Option<String>,
}

fn watermark_line(text: &str, when: Option<&str>) -> String {
    let mark = format!(
        "rotate(-45deg, text(size: 96pt, fill: luma(0, 10%), {}))",
        quoted(text)
    );
    match when {
        Some(test) => format!("{WATERMARK}if {test} {{ {mark} }})"),
        None => format!("{WATERMARK}{mark})"),
    }
}

fn find_watermark(text: &str) -> Option<(Range<usize>, Watermark)> {
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let written = line.trim_end_matches(['\r', '\n']);
        if let Some(rest) = written.strip_prefix(WATERMARK) {
            let when = rest
                .strip_prefix("if ")
                .and_then(read_test)
                .map(|(formula, _)| formula);
            let source = Source::detached(written);
            let mark = last_string(&LinkedNode::new(source.root()))?;
            let test = when.as_deref().and_then(test);
            if written == watermark_line(&mark, test.as_deref()) {
                let found = Watermark { text: mark, when };
                return Some((start..start + written.len(), found));
            }
        }
        start += line.len();
    }
    None
}

fn last_string(node: &LinkedNode) -> Option<String> {
    let own = node.get().cast::<ast::Str>().map(|s| s.get().to_string());
    node.children()
        .filter_map(|c| last_string(&c))
        .next_back()
        .or(own)
}

pub fn watermark(text: &str) -> Option<Watermark> {
    find_watermark(text).map(|(_, mark)| mark)
}
