//! Find in the words of a document. Code, comments and markup characters are
//! not searched.

use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::is_prose;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// A place in the source and what replacing it would put there.
pub(crate) struct Found {
    pub from: usize,
    pub to: usize,
    pub with: String,
}

/// The words as they read, with the source of each byte.
#[derive(Default)]
struct Visible {
    text: String,
    origin: Vec<(usize, usize)>,
}

impl Visible {
    fn push(&mut self, shown: &str, from: usize, to: usize) {
        self.text.push_str(shown);
        self.origin
            .extend(std::iter::repeat_n((from, to), shown.len()));
    }

    fn walk(&mut self, node: &LinkedNode) {
        let range = node.range();
        if matches!(
            node.kind(),
            SyntaxKind::Heading | SyntaxKind::ListItem | SyntaxKind::EnumItem
        ) {
            self.push("\n", range.start, range.start);
        }
        if node.children().len() == 0 {
            if !is_prose(node) {
                return;
            }
            let source = node.leaf_text().as_str();
            match node.kind() {
                SyntaxKind::Text | SyntaxKind::Link => {
                    for (at, c) in source.char_indices() {
                        let start = range.start + at;
                        self.push(c.encode_utf8(&mut [0; 4]), start, start + c.len_utf8());
                    }
                }
                SyntaxKind::Space => self.push(" ", range.start, range.end),
                SyntaxKind::SmartQuote => self.push(source, range.start, range.end),
                SyntaxKind::Escape => self.push(&source[1..], range.start, range.end),
                SyntaxKind::Shorthand => {
                    let shown = match source {
                        "~" => " ",
                        "--" => "–",
                        "---" => "—",
                        "..." => "…",
                        other => other,
                    };
                    self.push(shown, range.start, range.end);
                }
                _ => self.push("\n", range.start, range.end),
            }
            return;
        }
        for child in node.children() {
            self.walk(&child);
        }
    }
}

fn pattern(query: &Query) -> Result<Regex, String> {
    let mut pattern = match query.regex {
        true => query.text.clone(),
        false => regex::escape(&query.text),
    };
    if query.whole_word {
        pattern = format!(r"\b(?:{pattern})\b");
    }
    RegexBuilder::new(&pattern)
        .case_insensitive(!query.match_case)
        .build()
        .map_err(|_| "That is not a valid regular expression.".to_owned())
}

pub(crate) fn search(text: &str, query: &Query, replacement: &str) -> Result<Vec<Found>, String> {
    if query.text.is_empty() {
        return Ok(Vec::new());
    }
    let pattern = pattern(query)?;
    let source = Source::detached(text);
    let mut visible = Visible::default();
    visible.walk(&LinkedNode::new(source.root()));
    let found = pattern.captures_iter(&visible.text).filter_map(|captures| {
        let whole = captures.get(0)?;
        // A match stays within one paragraph.
        if whole.is_empty() || whole.as_str().contains('\n') {
            return None;
        }
        let mut with = String::new();
        match query.regex {
            true => captures.expand(replacement, &mut with),
            false => with.push_str(replacement),
        }
        Some(Found {
            from: visible.origin[whole.start()].0,
            to: visible.origin[whole.end() - 1].1,
            with,
        })
    });
    Ok(found.collect())
}

/// The source ranges of every match, in order.
pub fn find(text: &str, query: &Query) -> Result<Vec<(usize, usize)>, String> {
    let found = search(text, query, "")?;
    Ok(found.iter().map(|f| (f.from, f.to)).collect())
}
