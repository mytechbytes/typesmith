//! Headers and footers. Their content is ordinary markup bound to names in a
//! marked block, so it is edited like any other text and the file renders the
//! same without the Studio.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::component;
use crate::document::{Document, EditError};
use crate::section;

pub(crate) const BEGIN: &str = "// header:begin";
pub(crate) const END: &str = "// header:end";

/// Region names in the order they are written.
const NAMES: [&str; 6] = [
    "header",
    "header-first",
    "header-even",
    "footer",
    "footer-first",
    "footer-even",
];

/// The content of one header or footer, between its brackets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Region {
    pub name: String,
    pub from: usize,
    pub to: usize,
    /// The section that defines it. Later sections without their own follow it.
    pub section: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum HeaderOp {
    /// Adds headers and footers, or changes which variants there are.
    Set {
        first: bool,
        even: bool,
    },
    Remove,
}

fn block_range(text: &str) -> Option<Range<usize>> {
    let start = text.find(BEGIN)?;
    let end = start + text[start..].find(END)? + END.len();
    Some(start..end)
}

pub(crate) fn inside_block(text: &str, at: usize) -> bool {
    all_blocks(text).iter().any(|r| r.contains(&at))
}

fn all_blocks(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(found) = block_range(&text[from..]) {
        out.push(from + found.start..from + found.end);
        from += found.end;
    }
    out
}

/// The header block of one section.
fn section_block(text: &str, section: usize) -> Option<Range<usize>> {
    let scope = section::scope(text, section)?;
    let found = block_range(&text[scope.clone()])?;
    Some(scope.start + found.start..scope.start + found.end)
}

/// The headers and footers the document has.
pub fn regions(text: &str) -> Vec<Region> {
    let blocks = all_blocks(text);
    if blocks.is_empty() {
        return Vec::new();
    }
    let source = Source::detached(text);
    let mut out = Vec::new();
    for node in LinkedNode::new(source.root()).children() {
        if node.kind() != SyntaxKind::LetBinding
            || !blocks.iter().any(|b| b.contains(&node.offset()))
        {
            continue;
        }
        let name = node
            .children()
            .find_map(|c| c.get().cast::<ast::Ident>())
            .and_then(|i| i.as_str().strip_prefix("page-"));
        let content = node
            .children()
            .find(|c| c.kind() == SyntaxKind::ContentBlock);
        if let (Some(name), Some(content)) = (name, content)
            && NAMES.contains(&name)
        {
            let range = content.range();
            out.push(Region {
                name: name.to_owned(),
                from: range.start + 1,
                to: range.end - 1,
                section: section::section_at(text, node.offset()),
            });
        }
    }
    out
}

/// The header or footer that holds all of `from..to`.
pub(crate) fn region_at(text: &str, from: usize, to: usize) -> Option<Range<usize>> {
    regions(text)
        .into_iter()
        .find(|r| r.from <= from && to <= r.to)
        .map(|r| r.from..r.to)
        // The text inside a component is read on its own in the same way.
        .or_else(|| component::content_at(text, from, to))
}

fn choose(kind: &str, has: &dyn Fn(&str) -> bool) -> String {
    let base = format!("page-{kind}");
    let (mut lets, mut cases) = (String::new(), Vec::new());
    if has(&format!("{kind}-first")) {
        // The first page of the section being shown.
        lets.push_str(
            "let s = query(<section>).filter(m => m.location().page() <= here().page()); \
             let start = if s.len() > 0 { s.last().location().page() } else { 1 }; ",
        );
        cases.push(format!("if n == start {{ {base}-first }}"));
    }
    if has(&format!("{kind}-even")) {
        cases.push(format!("if calc.even(n) {{ {base}-even }}"));
    }
    if cases.is_empty() {
        return base;
    }
    format!(
        "context {{ let n = here().page(); {lets}{} else {{ {base} }} }}",
        cases.join(" else ")
    )
}

fn write(contents: &[(&str, &str)], eol: &str) -> String {
    let has = |name: &str| contents.iter().any(|c| c.0 == name);
    let mut lines = vec![BEGIN.to_owned()];
    for (name, content) in contents {
        lines.push(format!("#let page-{name} = [{content}]"));
    }
    lines.push(format!(
        "#set page(header: {}, footer: {})",
        choose("header", &has),
        choose("footer", &has)
    ));
    lines.push(END.to_owned());
    lines.join(eol)
}

/// A block's contents, or `None` when it was changed by hand.
fn managed<'a>(
    text: &'a str,
    block: Range<usize>,
    eol: &str,
) -> Option<Vec<(&'static str, &'a str)>> {
    let found: Vec<_> = regions(text)
        .into_iter()
        .filter(|r| block.contains(&r.from))
        .collect();
    let contents: Vec<_> = NAMES
        .iter()
        .filter_map(|name| {
            let region = found.iter().find(|r| r.name == *name)?;
            Some((*name, &text[region.from..region.to]))
        })
        .collect();
    (write(&contents, eol) == text[block]).then_some(contents)
}

/// Where the first section's new block goes: after the page setup, or else the
/// styles.
pub(crate) fn insertion(text: &str) -> usize {
    let after_line = |at: usize| at + text[at..].find('\n').map_or(text.len() - at, |i| i + 1);
    let styles = text.find("// styles:end").map(after_line).unwrap_or(0);
    let mut styles = styles.max(crate::data::definition_end(text));
    // The blank line after the field function.
    while text[styles..].starts_with(['\r', '\n']) {
        styles = after_line(styles);
    }
    if text[styles..].starts_with("#set page(") {
        after_line(styles)
    } else {
        styles
    }
}

impl Document {
    /// Adds, changes or removes a section's headers and footers as one undo
    /// step. A later section without its own starts from the one it follows.
    pub fn set_header(&mut self, op: &HeaderOp, section: usize) -> Result<(), EditError> {
        let eol = self.line_ending();
        let mut text = self.text().to_owned();
        let scope = section::scope(&text, section).ok_or(EditError::InvalidOffset)?;
        let own = section_block(&text, section);
        let followed = own
            .clone()
            .or_else(|| (0..section).rev().find_map(|s| section_block(&text, s)));
        let current = match followed {
            Some(block) => managed(&text, block, eol).ok_or(EditError::Protected)?,
            None => Vec::new(),
        };
        let block = match op {
            HeaderOp::Remove => None,
            HeaderOp::Set { first, even } => {
                let wanted = NAMES.iter().filter(|name| {
                    (*first || !name.ends_with("-first")) && (*even || !name.ends_with("-even"))
                });
                let contents: Vec<_> = wanted
                    .map(|name| {
                        let kept = current.iter().find(|c| c.0 == *name);
                        (*name, kept.map_or("", |c| c.1))
                    })
                    .collect();
                Some(write(&contents, eol))
            }
        };
        if section > 0 {
            let mut parts =
                section::Section::read(&text[scope.clone()], eol).ok_or(EditError::Protected)?;
            parts.header = block;
            text.replace_range(scope, &parts.write(eol));
        } else {
            match (own, block) {
                (Some(range), Some(block)) => text.replace_range(range, &block),
                (Some(mut range), None) => {
                    if text[range.end..].starts_with(eol) {
                        range.end += eol.len();
                    }
                    text.replace_range(range, "");
                }
                (None, Some(block)) => {
                    let at = insertion(&text);
                    let lead = if at > 0 && !text[..at].ends_with('\n') {
                        eol
                    } else {
                        ""
                    };
                    text.insert_str(at, &format!("{lead}{block}{eol}"));
                }
                (None, None) => {}
            }
        }
        self.set_text(&text);
        Ok(())
    }
}
