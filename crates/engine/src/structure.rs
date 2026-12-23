//! Reading and patching the parts of a document the workspace panels show.

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, EditError};

#[derive(Debug, Serialize)]
pub struct Heading {
    pub level: usize,
    pub title: String,
    /// Where the heading's text starts.
    pub offset: usize,
}

/// The headings written as markup, in source order.
pub fn outline(text: &str) -> Vec<Heading> {
    fn walk(node: &LinkedNode, out: &mut Vec<Heading>) {
        if let Some(heading) = node.get().cast::<ast::Heading>() {
            let body = node.children().find(|c| c.kind() == SyntaxKind::Markup);
            let title = body
                .as_ref()
                .map_or_else(String::new, |b| b.get().full_text().to_string());
            out.push(Heading {
                level: heading.depth().get(),
                title,
                offset: body.map_or(node.offset(), |b| b.offset()),
            });
        }
        for child in node.children() {
            walk(&child, out);
        }
    }
    let source = Source::detached(text);
    let mut out = Vec::new();
    walk(&LinkedNode::new(source.root()), &mut out);
    out
}

/// Title and author from `#set document(...)`. A value that is not plain text
/// is `None` and cannot be changed here.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Properties {
    pub title: Option<String>,
    pub author: Option<String>,
}

const NAMES: [&str; 2] = ["title", "author"];

/// The arguments node of the first top-level `#set document(...)`.
fn set_document(source: &Source) -> Option<LinkedNode<'_>> {
    LinkedNode::new(source.root())
        .children()
        .filter(|node| {
            node.get().cast::<ast::SetRule>().is_some_and(
                |rule| matches!(rule.target(), ast::Expr::Ident(i) if i.as_str() == "document"),
            )
        })
        .find_map(|rule| rule.children().find(|c| c.kind() == SyntaxKind::Args))
}

fn named<'a>(args: &LinkedNode<'a>, name: &str) -> Option<LinkedNode<'a>> {
    args.children().find(|child| {
        child
            .get()
            .cast::<ast::Named>()
            .is_some_and(|n| n.name().as_str() == name)
    })
}

pub fn properties(text: &str) -> Properties {
    let source = Source::detached(text);
    let Some(args) = set_document(&source) else {
        return Properties {
            title: Some(String::new()),
            author: Some(String::new()),
        };
    };
    let read = |name| match named(&args, name) {
        None => Some(String::new()),
        Some(node) => match node.get().cast::<ast::Named>()?.expr() {
            ast::Expr::Str(value) => Some(value.get().to_string()),
            _ => None,
        },
    };
    Properties {
        title: read("title"),
        author: read("author"),
    }
}

fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' | '\r' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The text with the given property set. An empty value removes the argument.
fn with_property(text: &str, name: &str, value: &str) -> String {
    let source = Source::detached(text);
    let mut result = text.to_owned();
    let Some(args) = set_document(&source) else {
        if !value.is_empty() {
            let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
            result.insert_str(0, &format!("#set document({name}: {}){eol}", quoted(value)));
        }
        return result;
    };
    match named(&args, name) {
        Some(node) if !value.is_empty() => {
            let value_node = node
                .children()
                .next_back()
                .expect("a named argument has a value");
            result.replace_range(value_node.range(), &quoted(value));
        }
        Some(node) => {
            // Remove the argument together with one neighbouring comma.
            let mut range = node.range();
            let rest = &text[range.end..];
            let after = rest.trim_start();
            if let Some(after) = after.strip_prefix(',') {
                range.end = text.len() - after.trim_start().len();
            } else {
                let before = text[..range.start].trim_end();
                if let Some(before) = before.strip_suffix(',') {
                    range.start = before.len();
                }
            }
            result.replace_range(range, "");
        }
        None if !value.is_empty() => {
            let close = args.range().end - 1;
            let inner = text[args.range().start + 1..close].trim_end();
            let separator = if inner.is_empty() || inner.ends_with(',') {
                ""
            } else {
                ", "
            };
            result.insert_str(close, &format!("{separator}{name}: {}", quoted(value)));
        }
        None => {}
    }
    result
}

impl Document {
    /// Changes the document properties as one undo step.
    pub fn set_properties(&mut self, wanted: &Properties) -> Result<(), EditError> {
        let current = properties(self.text());
        let mut text = self.text().to_owned();
        for (name, want, have) in [
            (NAMES[0], &wanted.title, &current.title),
            (NAMES[1], &wanted.author, &current.author),
        ] {
            match (want, have) {
                (Some(want), Some(have)) if want != have => {
                    text = with_property(&text, name, want);
                }
                (Some(_), None) => return Err(EditError::Protected),
                _ => {}
            }
        }
        self.set_text(&text);
        Ok(())
    }
}
