//! Pictures. Each is one expression the Studio can read back in full: an
//! `image`, optionally in a figure with a caption, aligned, or boxed to sit in
//! a line of text.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, EditError};
use crate::header;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    /// Relative to the document's folder.
    pub path: String,
    /// A length such as `8cm` or `50%`; `None` for the natural size.
    pub width: Option<String>,
    pub alt: Option<String>,
    /// Markup, as written between the brackets.
    pub caption: Option<String>,
    /// `left`, `center` or `right`; `None` leaves Typst's own.
    pub align: Option<String>,
    /// Sits inside a line of text.
    pub inline: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum PictureOp {
    Insert {
        at: usize,
        path: String,
        inline: bool,
    },
    /// Changes the picture that starts at `at`.
    Change {
        at: usize,
        picture: Picture,
    },
    Remove {
        at: usize,
    },
}

const UNITS: [ast::Unit; 4] = [
    ast::Unit::Cm,
    ast::Unit::Mm,
    ast::Unit::Pt,
    ast::Unit::Percent,
];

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

fn image(picture: &Picture) -> String {
    let mut args = vec![quoted(&picture.path)];
    if let Some(width) = &picture.width {
        args.push(format!("width: {width}"));
    }
    if let Some(alt) = &picture.alt {
        args.push(format!("alt: {}", quoted(alt)));
    }
    format!("image({})", args.join(", "))
}

pub(crate) fn write(picture: &Picture) -> String {
    let mut body = image(picture);
    if let Some(caption) = &picture.caption {
        body = format!("figure({body}, caption: [{caption}])");
    }
    if picture.inline {
        return format!("#box({body})");
    }
    match &picture.align {
        Some(align) => format!("#align({align}, {body})"),
        None => format!("#{body}"),
    }
}

fn read_call(expr: ast::Expr, picture: &mut Picture) -> Option<()> {
    let ast::Expr::FuncCall(call) = expr else {
        return None;
    };
    let ast::Expr::Ident(name) = call.callee() else {
        return None;
    };
    let mut args = call.args().items();
    match name.as_str() {
        "box" => {
            picture.inline = true;
            let ast::Arg::Pos(body) = args.next()? else {
                return None;
            };
            read_call(body, picture)
        }
        "align" => {
            let ast::Arg::Pos(ast::Expr::Ident(align)) = args.next()? else {
                return None;
            };
            picture.align = Some(align.as_str().to_owned());
            let ast::Arg::Pos(body) = args.next()? else {
                return None;
            };
            read_call(body, picture)
        }
        "figure" => {
            let ast::Arg::Pos(body) = args.next()? else {
                return None;
            };
            let ast::Arg::Named(caption) = args.next()? else {
                return None;
            };
            let ast::Expr::ContentBlock(content) = caption.expr() else {
                return None;
            };
            picture.caption = Some(
                ast::AstNode::to_untyped(content.body())
                    .full_text()
                    .to_string(),
            );
            read_call(body, picture)
        }
        "image" => {
            for arg in args {
                match arg {
                    ast::Arg::Pos(ast::Expr::Str(path)) => picture.path = path.get().to_string(),
                    ast::Arg::Named(n) => match (n.name().as_str(), n.expr()) {
                        ("width", ast::Expr::Numeric(value)) => {
                            let (number, unit) = value.get();
                            let suffix = match unit {
                                u if !UNITS.contains(&u) => return None,
                                ast::Unit::Cm => "cm",
                                ast::Unit::Mm => "mm",
                                ast::Unit::Pt => "pt",
                                _ => "%",
                            };
                            picture.width = Some(format!("{number}{suffix}"));
                        }
                        ("alt", ast::Expr::Str(alt)) => picture.alt = Some(alt.get().to_string()),
                        _ => return None,
                    },
                    _ => return None,
                }
            }
            Some(())
        }
        _ => None,
    }
}

/// Reads `#...`, or `None` when it is not written the way the Studio writes it.
fn parse(text: &str) -> Option<Picture> {
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let expr = root
        .children()
        .find_map(|c| c.get().cast::<ast::Expr>().filter(|_| c.offset() == 1))?;
    let mut picture = Picture::default();
    read_call(expr, &mut picture)?;
    (write(&picture) == text).then_some(picture)
}

/// The whole `#...` expression around a node of the `image` call.
pub(crate) fn expression(node: &LinkedNode, text: &str) -> Option<(Range<usize>, Picture)> {
    let mut found = node.clone();
    while let Some(parent) = found.parent() {
        if matches!(parent.kind(), SyntaxKind::Markup | SyntaxKind::Code) {
            break;
        }
        found = parent.clone();
    }
    let range = found.range().start.checked_sub(1)?..found.range().end;
    let picture = parse(text.get(range.clone())?)?;
    Some((range, picture))
}

/// The picture whose expression starts at `at`.
pub fn picture_at(text: &str, at: usize) -> Option<(Range<usize>, Picture)> {
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let leaf = root.leaf_at(at, typst_syntax::Side::After)?;
    if leaf.kind() != SyntaxKind::Hash || leaf.offset() != at {
        return None;
    }
    let call = leaf.next_sibling()?;
    expression(&call, text).filter(|found| found.0.start == at)
}

/// The length of a picture that ends `text`.
pub(crate) fn picture_before(text: &str) -> Option<usize> {
    let body = text.strip_suffix(';').unwrap_or(text);
    let line = body.rfind('\n').map_or(0, |i| i + 1);
    body[line..]
        .match_indices('#')
        .map(|(i, _)| line + i)
        .find(|&start| parse(&body[start..]).is_some())
        .map(|start| text.len() - start)
}

fn valid(picture: &Picture) -> bool {
    let width = picture.width.as_deref().is_none_or(|w| {
        ["cm", "mm", "pt", "%"].iter().any(|unit| {
            w.strip_suffix(unit)
                .and_then(|n| n.parse::<f64>().ok())
                .is_some_and(|n| n > 0.0 && n.is_finite())
        })
    });
    let align = picture
        .align
        .as_deref()
        .is_none_or(|a| ["left", "center", "right"].contains(&a));
    width && align && !picture.path.is_empty()
}

impl Document {
    /// Inserts, changes or removes a picture. Returns the range of the picture,
    /// or an empty range where the caret belongs.
    pub fn picture(&mut self, op: &PictureOp) -> Result<(usize, usize), EditError> {
        let eol = self.line_ending();
        match op {
            PictureOp::Insert { at, path, inline } => {
                let at = *at;
                if !self.text().is_char_boundary(at) {
                    return Err(EditError::InvalidOffset);
                }
                // Inside a header the blank lines must stay within its brackets.
                if let Some(region) = header::region_at(self.text(), at, at) {
                    let start = region.start;
                    let inner = PictureOp::Insert {
                        at: at - start,
                        path: path.clone(),
                        inline: *inline,
                    };
                    return self
                        .within(region, at, false, |sub| {
                            let (from, to) = sub.picture(&inner)?;
                            Ok(((from, to), to))
                        })
                        .map(|(from, to)| (from + start, to + start));
                }
                let picture = Picture {
                    path: path.clone(),
                    inline: *inline,
                    ..Picture::default()
                };
                let mut written = write(&picture);
                let (range, cursor) = if *inline {
                    let joins = |c: char| c.is_alphanumeric() || "_-.([".contains(c);
                    if self.text()[at..].starts_with(joins) {
                        written.push(';');
                    }
                    (at..at, at + written.len())
                } else {
                    // A paragraph of its own, with the caret on the next one.
                    let before = self.text()[..at].trim_end().len();
                    let after = self.text().len() - self.text()[at..].trim_start().len();
                    let gap = eol.repeat(2);
                    if before > 0 {
                        written.insert_str(0, &gap);
                    }
                    written.push_str(&gap);
                    (before..after.max(before), before + written.len())
                };
                self.splice(range, written, at, cursor)?;
                Ok((cursor, cursor))
            }
            PictureOp::Change { at, picture } => {
                let (range, _) = picture_at(self.text(), *at).ok_or(EditError::Protected)?;
                if !valid(picture) {
                    return Err(EditError::Protected);
                }
                let written = write(picture);
                let end = range.start + written.len();
                let start = range.start;
                self.splice(range, written, start, end)?;
                Ok((start, end))
            }
            PictureOp::Remove { at } => {
                let (mut range, picture) =
                    picture_at(self.text(), *at).ok_or(EditError::Protected)?;
                if !picture.inline {
                    // Take the blank lines that set it apart.
                    let before = self.text()[..range.start].trim_end().len();
                    let after = self.text().len() - self.text()[range.end..].trim_start().len();
                    range = before..after;
                } else if self.text()[range.end..].starts_with(';') {
                    range.end += 1;
                }
                let alone = range.start == 0 || range.end == self.text().len();
                let kept = if picture.inline || alone {
                    String::new()
                } else {
                    eol.repeat(2)
                };
                let cursor = range.start + kept.len();
                self.splice(range, kept, cursor, cursor)?;
                Ok((cursor, cursor))
            }
        }
    }
}
