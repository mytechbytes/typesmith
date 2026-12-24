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
#[serde(rename_all = "camelCase", default)]
pub struct Picture {
    /// Relative to the document's folder.
    pub path: String,
    /// A length such as `8cm` or `50%`; `None` for the natural size.
    pub width: Option<String>,
    /// With both set, the picture is cropped to fill them.
    pub height: Option<String>,
    /// The thickness of the border, such as `1pt`; `None` for no border.
    pub border: Option<String>,
    /// `#rrggbb`; black when not set.
    pub border_color: Option<String>,
    /// `dashed` or `dotted`; `None` for a solid line.
    pub border_style: Option<String>,
    pub radius: Option<String>,
    /// Background, `#rrggbb`.
    pub fill: Option<String>,
    pub padding: Option<String>,
    /// Space around a picture on its own line.
    pub above: Option<String>,
    pub below: Option<String>,
    pub alt: Option<String>,
    /// Markup, as written between the brackets.
    pub caption: Option<String>,
    /// What cross-references call a captioned picture.
    pub label: Option<String>,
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
        picture: Box<Picture>,
    },
    Remove {
        at: usize,
    },
}

pub(crate) fn quoted(value: &str) -> String {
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
    if let Some(height) = &picture.height {
        args.push(format!("height: {height}"));
    }
    if let Some(alt) = &picture.alt {
        args.push(format!("alt: {}", quoted(alt)));
    }
    format!("image({})", args.join(", "))
}

/// The box that draws the border and background, if there is one.
fn frame(picture: &Picture, body: String) -> String {
    let mut args = Vec::new();
    if let Some(thickness) = &picture.border {
        let paint = picture.border_color.as_deref().unwrap_or("#000000");
        let dash = picture
            .border_style
            .as_ref()
            .map_or(String::new(), |d| format!(", dash: {}", quoted(d)));
        args.push(format!(
            "stroke: (paint: rgb({}), thickness: {thickness}{dash})",
            quoted(paint)
        ));
    }
    if let Some(radius) = &picture.radius {
        // Without clipping the picture would keep its square corners.
        args.push(format!("radius: {radius}, clip: true"));
    }
    if let Some(fill) = &picture.fill {
        args.push(format!("fill: rgb({})", quoted(fill)));
    }
    if let Some(padding) = &picture.padding {
        args.push(format!("inset: {padding}"));
    }
    if args.is_empty() {
        body
    } else {
        format!("box({}, {body})", args.join(", "))
    }
}

pub(crate) fn write(picture: &Picture) -> String {
    let mut body = frame(picture, image(picture));
    if let Some(caption) = &picture.caption {
        body = format!("figure({body}, caption: [{caption}])");
        // Inside brackets the label stays with the figure, however wrapped.
        if let Some(label) = &picture.label {
            body = format!("[#{body} <{label}>]");
        }
    }
    if picture.inline {
        return format!("#box({body})");
    }
    let spacing: Vec<String> = [("above", &picture.above), ("below", &picture.below)]
        .into_iter()
        .filter_map(|(name, value)| value.as_ref().map(|v| format!("{name}: {v}")))
        .collect();
    if !spacing.is_empty() {
        body = format!("block({}, {body})", spacing.join(", "));
    }
    match &picture.align {
        Some(align) => format!("#align({align}, {body})"),
        None => format!("#{body}"),
    }
}

/// A number with one of the units the Studio writes.
pub(crate) fn length(expr: ast::Expr) -> Option<String> {
    let ast::Expr::Numeric(value) = expr else {
        return None;
    };
    let (number, unit) = value.get();
    let suffix = match unit {
        ast::Unit::Cm => "cm",
        ast::Unit::Mm => "mm",
        ast::Unit::In => "in",
        ast::Unit::Pt => "pt",
        ast::Unit::Percent => "%",
        _ => return None,
    };
    Some(format!("{number}{suffix}"))
}

fn string(expr: ast::Expr) -> Option<String> {
    match expr {
        ast::Expr::Str(value) => Some(value.get().to_string()),
        _ => None,
    }
}

/// `rgb("#rrggbb")`.
pub(crate) fn colour(expr: ast::Expr) -> Option<String> {
    let ast::Expr::FuncCall(call) = expr else {
        return None;
    };
    match call.args().items().next()? {
        ast::Arg::Pos(value) => string(value),
        _ => None,
    }
}

/// Thickness, colour and dash of `(paint: .., thickness: .., dash: ..)`.
pub(crate) type Stroke = (Option<String>, Option<String>, Option<String>);

pub(crate) fn read_stroke(expr: ast::Expr) -> Option<Stroke> {
    let ast::Expr::Dict(dict) = expr else {
        return None;
    };
    let (mut thickness, mut paint, mut dash) = (None, None, None);
    for item in dict.items() {
        let ast::DictItem::Named(named) = item else {
            return None;
        };
        match named.name().as_str() {
            "paint" => paint = Some(colour(named.expr())?),
            "thickness" => thickness = Some(length(named.expr())?),
            "dash" => dash = Some(string(named.expr())?),
            _ => return None,
        }
    }
    Some((thickness, paint, dash))
}

fn read_call(expr: ast::Expr, picture: &mut Picture) -> Option<()> {
    if let ast::Expr::ContentBlock(block) = expr {
        let mut figure = None;
        for part in block.body().exprs() {
            match part {
                ast::Expr::FuncCall(_) => figure = Some(part),
                ast::Expr::Label(label) => picture.label = Some(label.get().to_owned()),
                ast::Expr::Space(_) => {}
                _ => return None,
            }
        }
        return read_call(figure?, picture);
    }
    let ast::Expr::FuncCall(call) = expr else {
        return None;
    };
    let ast::Expr::Ident(name) = call.callee() else {
        return None;
    };
    let mut body = None;
    let mut positional = Vec::new();
    let mut named = Vec::new();
    for arg in call.args().items() {
        match arg {
            ast::Arg::Pos(value) => positional.push(value),
            ast::Arg::Named(n) => named.push((n.name().as_str(), n.expr())),
            _ => return None,
        }
    }
    match (name.as_str(), positional.as_slice()) {
        // A box with settings is the frame; a bare one puts the picture in a line.
        ("box", [inner]) => {
            picture.inline |= named.is_empty();
            for (name, value) in named {
                match name {
                    "stroke" => {
                        (picture.border, picture.border_color, picture.border_style) =
                            read_stroke(value)?;
                    }
                    "radius" => picture.radius = Some(length(value)?),
                    "clip" => {}
                    "fill" => picture.fill = Some(colour(value)?),
                    "inset" => picture.padding = Some(length(value)?),
                    _ => return None,
                }
            }
            body = Some(*inner);
        }
        ("block", [inner]) => {
            for (name, value) in named {
                match name {
                    "above" => picture.above = Some(length(value)?),
                    "below" => picture.below = Some(length(value)?),
                    _ => return None,
                }
            }
            body = Some(*inner);
        }
        ("align", [ast::Expr::Ident(align), inner]) => {
            picture.align = Some(align.as_str().to_owned());
            body = Some(*inner);
        }
        ("figure", [inner]) => {
            let [("caption", ast::Expr::ContentBlock(content))] = named.as_slice() else {
                return None;
            };
            let markup = ast::AstNode::to_untyped(content.body()).full_text();
            picture.caption = Some(markup.to_string());
            body = Some(*inner);
        }
        ("image", [ast::Expr::Str(path)]) => {
            picture.path = path.get().to_string();
            for (name, value) in named {
                match name {
                    "width" => picture.width = Some(length(value)?),
                    "height" => picture.height = Some(length(value)?),
                    "alt" => picture.alt = Some(string(value)?),
                    _ => return None,
                }
            }
        }
        _ => return None,
    }
    body.map_or(Some(()), |inner| read_call(inner, picture))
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

pub(crate) fn measure(value: &Option<String>, units: &[&str], zero: bool) -> bool {
    value.as_deref().is_none_or(|value| {
        units.iter().any(|unit| {
            value
                .strip_suffix(unit)
                .and_then(|n| n.parse::<f64>().ok())
                .is_some_and(|n| n.is_finite() && (n > 0.0 || zero && n == 0.0))
        })
    })
}

fn valid(picture: &Picture) -> bool {
    const SIZES: [&str; 5] = ["cm", "mm", "in", "pt", "%"];
    let colour = |value: &Option<String>| {
        value.as_deref().is_none_or(|c| {
            c.strip_prefix('#')
                .is_some_and(|hex| hex.len() == 6 && hex.chars().all(|d| d.is_ascii_hexdigit()))
        })
    };
    let one_of = |value: &Option<String>, allowed: &[&str]| {
        value.as_deref().is_none_or(|v| allowed.contains(&v))
    };
    measure(&picture.width, &SIZES, false)
        && measure(&picture.height, &SIZES, false)
        && measure(&picture.border, &["pt"], false)
        && [
            &picture.radius,
            &picture.padding,
            &picture.above,
            &picture.below,
        ]
        .iter()
        .all(|value| measure(value, &["pt"], true))
        && colour(&picture.border_color)
        && colour(&picture.fill)
        && one_of(&picture.border_style, &["dashed", "dotted"])
        && one_of(&picture.align, &["left", "center", "right"])
        && !picture.path.is_empty()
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
                let mut picture = (**picture).clone();
                // These mean nothing inside a line.
                if picture.inline {
                    (picture.align, picture.above, picture.below) = (None, None, None);
                }
                let written = write(&picture);
                // Never write what could not be read back, such as a caption
                // that closes its own brackets.
                if parse(&written).is_none() {
                    return Err(EditError::Protected);
                }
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
