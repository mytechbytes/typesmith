//! Checking the words: spelling and grammar, counts and accessibility. Only the
//! prose is read, never code, and places are given back as source offsets.

use std::collections::HashSet;
use std::ops::Range;

use harper_core::linting::{LintGroup, LintKind, Linter, Suggestion};
use harper_core::parsers::PlainEnglish;
use harper_core::spell::FstDictionary;
use harper_core::{Dialect, Document as Prose, remove_overlaps};
use serde::Serialize;
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};
use unicode_segmentation::UnicodeSegmentation;

use crate::structure::{outline, properties};

/// The words of a document and where each of their characters was written.
#[derive(Default)]
struct Words {
    text: String,
    /// The source bytes of each character of `text`.
    places: Vec<Range<usize>>,
}

impl Words {
    fn push(&mut self, c: char, place: Range<usize>) {
        // Typst prints a run of spaces as one.
        if c == ' ' && (self.text.is_empty() || self.text.ends_with([' ', '\n'])) {
            return;
        }
        self.text.push(c);
        self.places.push(place);
    }

    fn end_block(&mut self, at: usize) {
        if self.text.is_empty() || self.text.ends_with("\n\n") {
            return;
        }
        if self.text.ends_with(' ') {
            self.text.pop();
            self.places.pop();
        }
        while !self.text.ends_with("\n\n") {
            self.text.push('\n');
            self.places.push(at..at);
        }
    }
}

fn words(text: &str) -> Words {
    fn walk(node: &LinkedNode, out: &mut Words) {
        let range = node.range();
        let in_markup = node.parent_kind() == Some(SyntaxKind::Markup);
        match node.kind() {
            SyntaxKind::Text if in_markup => {
                for (i, c) in node.leaf_text().char_indices() {
                    out.push(c, range.start + i..range.start + i + c.len_utf8());
                }
            }
            SyntaxKind::Space if in_markup => out.push(' ', range),
            SyntaxKind::SmartQuote => {
                let quote = node.leaf_text().chars().next().unwrap_or('"');
                out.push(quote, range);
            }
            SyntaxKind::Escape if in_markup => {
                if let Some(c) = node.leaf_text().chars().nth(1) {
                    out.push(c, range);
                }
            }
            SyntaxKind::Linebreak | SyntaxKind::Parbreak => out.end_block(range.start),
            SyntaxKind::LineComment | SyntaxKind::BlockComment => {}
            // Code and formulas are not prose.
            SyntaxKind::Raw | SyntaxKind::Equation | SyntaxKind::Ref => {}
            _ => {
                let block = matches!(
                    node.kind(),
                    SyntaxKind::Heading
                        | SyntaxKind::ListItem
                        | SyntaxKind::EnumItem
                        | SyntaxKind::ContentBlock
                );
                if block {
                    out.end_block(range.start);
                }
                for child in node.children() {
                    walk(&child, out);
                }
                // Brackets right after a word, as in `#emph[…]`, stay in the line.
                if block && node.kind() != SyntaxKind::ContentBlock {
                    out.end_block(range.end);
                }
            }
        }
    }
    let mut out = Words::default();
    walk(&LinkedNode::new(Source::detached(text).root()), &mut out);
    out
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fix {
    /// What to show on the button.
    pub label: String,
    pub from: usize,
    pub to: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub from: usize,
    pub to: usize,
    /// Such as "Spelling" or "Accessibility".
    pub kind: String,
    pub message: String,
    /// The words found fault with.
    pub words: String,
    pub spelling: bool,
    pub fixes: Vec<Fix>,
}

/// The dialects offered, by the names the app uses.
pub const DIALECTS: [&str; 5] = ["british", "american", "canadian", "australian", "indian"];

pub struct Proofer {
    dialect: String,
    rules: LintGroup,
}

impl Proofer {
    pub fn new(dialect: &str) -> Self {
        let kind = match dialect {
            "american" => Dialect::American,
            "canadian" => Dialect::Canadian,
            "australian" => Dialect::Australian,
            "indian" => Dialect::Indian,
            _ => Dialect::British,
        };
        Self {
            dialect: dialect.to_owned(),
            rules: LintGroup::new_curated(FstDictionary::curated(), kind),
        }
    }

    pub fn dialect(&self) -> &str {
        &self.dialect
    }

    /// Spelling and grammar. Words in `known` are not called misspelt.
    pub fn check(&mut self, text: &str, known: &HashSet<String>) -> Vec<Finding> {
        let words = words(text);
        let prose = Prose::new(&words.text, &PlainEnglish, &FstDictionary::curated());
        let mut lints = self.rules.lint(&prose);
        remove_overlaps(&mut lints);
        let chars: Vec<char> = words.text.chars().collect();
        let mut found: Vec<Finding> = lints
            .into_iter()
            .filter_map(|lint| {
                let (start, end) = (lint.span.start, lint.span.end);
                let found: String = chars.get(start..end)?.iter().collect();
                let spelling = matches!(lint.lint_kind, LintKind::Spelling);
                if start == end || spelling && known.contains(&found.to_lowercase()) {
                    return None;
                }
                let from = words.places[start].start;
                let to = words.places[end - 1].end;
                // Replacing across markup would undo it, so no fix is offered.
                let plain = text.get(from..to) == Some(found.as_str());
                let fixes = lint
                    .suggestions
                    .iter()
                    .filter(|s| plain || matches!(s, Suggestion::InsertAfter(_)))
                    .take(4)
                    .map(|suggestion| match suggestion {
                        Suggestion::ReplaceWith(with) => {
                            let with: String = with.iter().collect();
                            Fix {
                                label: with.clone(),
                                from,
                                to,
                                text: with,
                            }
                        }
                        Suggestion::InsertAfter(with) => {
                            let with: String = with.iter().collect();
                            Fix {
                                label: format!("Add “{with}”"),
                                from: to,
                                to,
                                text: with,
                            }
                        }
                        Suggestion::Remove => Fix {
                            label: "Remove".into(),
                            from,
                            to,
                            text: String::new(),
                        },
                    })
                    .collect();
                Some(Finding {
                    from,
                    to,
                    kind: format!("{:?}", lint.lint_kind),
                    message: quoted(&lint.message),
                    words: found,
                    spelling,
                    fixes,
                })
            })
            .collect();
        for twice in repeated(text, &words) {
            if !found.iter().any(|f| f.from < twice.to && twice.from < f.to) {
                found.push(twice);
            }
        }
        found.sort_by_key(|f| f.from);
        found
    }
}

/// The checker marks words in its messages as code; they read better quoted.
fn quoted(message: &str) -> String {
    let mut open = false;
    message
        .chars()
        .map(|c| match c {
            '`' => {
                open = !open;
                if open { '“' } else { '”' }
            }
            c => c,
        })
        .collect()
}

/// A word written twice running. The checker only knows of some such pairs.
fn repeated(text: &str, words: &Words) -> Vec<Finding> {
    let chars: Vec<(usize, char)> = words.text.char_indices().collect();
    let at = |byte: usize| chars.partition_point(|(b, _)| *b < byte);
    let mut found = Vec::new();
    let mut last: Option<(usize, &str)> = None;
    for (byte, word) in words.text.unicode_word_indices() {
        if let Some((end, before)) = last
            && &words.text[end..byte] == " "
            && before.to_lowercase() == word.to_lowercase()
            && word.chars().all(char::is_alphabetic)
            // Both are often meant.
            && !["had", "that"].contains(&word.to_lowercase().as_str())
        {
            let (space, start) = (at(end), at(byte));
            let after = words.places[at(byte + word.len()) - 1].end;
            let from = words.places[start].start;
            let cut = words.places[space].start;
            let fixes = (text.get(cut..after) == Some(&format!(" {word}")))
                .then(|| Fix {
                    label: "Remove".into(),
                    from: cut,
                    to: after,
                    text: String::new(),
                })
                .into_iter()
                .collect();
            found.push(Finding {
                from,
                to: after,
                kind: "Repetition".into(),
                message: "This word is written twice.".into(),
                words: word.into(),
                spelling: false,
                fixes,
            });
        }
        last = Some((byte + word.len(), word));
    }
    found
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub words: usize,
    /// Characters, spaces included.
    pub characters: usize,
    pub without_spaces: usize,
}

/// The printed words written between two offsets, a blank line between blocks.
pub fn printed(text: &str, from: usize, to: usize) -> String {
    let words = words(text);
    let chosen: String = words
        .text
        .chars()
        .zip(&words.places)
        .filter(|(_, place)| place.start >= from && place.end <= to)
        .map(|(c, _)| c)
        .collect();
    chosen.trim().to_owned()
}

/// Counts of the printed words written between two offsets.
pub fn counts(text: &str, from: usize, to: usize) -> Counts {
    let chosen = printed(text, from, to);
    let printed = || chosen.graphemes(true).filter(|g| !g.contains('\n'));
    Counts {
        words: chosen.unicode_words().count(),
        characters: printed().count(),
        without_spaces: printed().filter(|g| !g.trim().is_empty()).count(),
    }
}

/// What makes a document harder to use with a screen reader.
pub fn accessibility(text: &str) -> Vec<Finding> {
    fn finding(from: usize, to: usize, message: &str, words: &str) -> Finding {
        Finding {
            from,
            to,
            kind: "Accessibility".into(),
            message: message.into(),
            words: words.into(),
            spelling: false,
            fixes: Vec::new(),
        }
    }
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<Finding>) {
        if let Some(call) = node.get().cast::<ast::FuncCall>()
            && let ast::Expr::Ident(name) = call.callee()
        {
            let named = |wanted: &str| {
                call.args()
                    .items()
                    .any(|a| matches!(a, ast::Arg::Named(n) if n.name().as_str() == wanted))
            };
            let range = node.range();
            match name.as_str() {
                "image" if !named("alt") => out.push(finding(
                    range.start,
                    range.end,
                    "This picture has no description for those who cannot see it.",
                    "Picture",
                )),
                "table"
                    if !call.args().items().any(|a| {
                        matches!(a, ast::Arg::Pos(ast::Expr::FuncCall(c))
                            if matches!(c.callee(), ast::Expr::FieldAccess(f)
                                if f.field().as_str() == "header"))
                    }) =>
                {
                    out.push(finding(
                        range.start,
                        range.end,
                        "This table has no header row to name its columns.",
                        "Table",
                    ));
                }
                "link" => {
                    let said: String = words(&text[node.offset() - 1..range.end])
                        .text
                        .trim()
                        .to_lowercase();
                    if matches!(said.as_str(), "here" | "click here" | "link" | "this link") {
                        out.push(finding(
                            range.start,
                            range.end,
                            "Say where the link goes, not just “here”.",
                            &said,
                        ));
                    }
                }
                _ => {}
            }
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    if properties(text).title.is_none_or(|t| t.trim().is_empty()) {
        out.push(finding(
            0,
            0,
            "The document has no title. Set one under Document in Properties.",
            "Title",
        ));
    }
    let mut last = 0;
    for heading in outline(text) {
        if heading.level > last + 1 {
            out.push(finding(
                heading.offset,
                heading.offset,
                "A heading level is skipped before this one.",
                &heading.title,
            ));
        }
        last = heading.level;
    }
    walk(
        &LinkedNode::new(Source::detached(text).root()),
        text,
        &mut out,
    );
    out
}
