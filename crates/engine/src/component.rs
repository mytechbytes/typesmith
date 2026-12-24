//! Components: containers, columns, dividers, spacers and shapes. Each is one
//! call the Studio can read back in full. Text inside a component's brackets is
//! edited like a document of its own.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast::{self, AstNode};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, EditError};
use crate::header;
use crate::picture::{colour, length, measure, quoted, read_stroke};
use crate::table;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A container or card.
    #[default]
    Box,
    Columns,
    Divider,
    Spacer,
    Rectangle,
    Square,
    Circle,
    Ellipse,
    Line,
}

impl Kind {
    pub fn is_shape(self) -> bool {
        use Kind::{Circle, Ellipse, Line, Rectangle, Square};
        matches!(self, Rectangle | Square | Circle | Ellipse | Line)
    }

    /// Drawn on the page, so it can be clicked and selected there.
    pub(crate) fn is_drawn(self) -> bool {
        self.is_shape() || self == Kind::Divider
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Component {
    pub kind: Kind,
    /// Of a box or shape, or the length of a divider or line.
    pub width: Option<String>,
    /// Of a box, rectangle or ellipse, or the size of a spacer.
    pub height: Option<String>,
    pub inset: Option<String>,
    /// The thickness of the border or divider.
    pub stroke: Option<String>,
    pub stroke_color: Option<String>,
    pub stroke_style: Option<String>,
    pub radius: Option<String>,
    pub fill: Option<String>,
    pub above: Option<String>,
    pub below: Option<String>,
    pub gutter: Option<String>,
    /// Of a line, such as `45deg`.
    pub angle: Option<String>,
    /// `left`, `center` or `right`, for a shape on its own line.
    pub align: Option<String>,
    /// A shape that sits inside a line of text.
    pub inline: bool,
    /// The share of each column, such as `1fr`.
    pub widths: Vec<String>,
    /// The markup inside, one for a box and one for each column.
    #[serde(skip)]
    pub(crate) bodies: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ComponentOp {
    /// `container`, `card`, `columns`, `divider`, `spacer`, `rectangle`,
    /// `square`, `circle`, `ellipse` or `line`.
    Insert { at: usize, name: String },
    /// Changes the settings of the component that starts at `at`.
    Change {
        at: usize,
        component: std::boxed::Box<Component>,
    },
    /// Removes it, leaving its text behind if `keep` is set.
    Remove { at: usize, keep: bool },
}

fn preset(name: &str) -> Option<Component> {
    let some = |v: &str| Some(v.to_owned());
    let mut c = Component::default();
    match name {
        "container" => {
            (c.width, c.stroke, c.inset) = (some("100%"), some("0.5pt"), some("8pt"));
            c.bodies = vec!["Text".into()];
        }
        "card" => {
            (c.width, c.fill) = (some("100%"), some("#f2f2f2"));
            (c.radius, c.inset) = (some("6pt"), some("12pt"));
            c.bodies = vec!["Text".into()];
        }
        "columns" => {
            c.kind = Kind::Columns;
            c.widths = vec!["1fr".into(), "1fr".into()];
            c.gutter = some("12pt");
            c.bodies = vec!["Left".into(), "Right".into()];
        }
        "divider" => {
            c.kind = Kind::Divider;
            (c.width, c.stroke) = (some("100%"), some("0.5pt"));
        }
        "spacer" => {
            c.kind = Kind::Spacer;
            c.height = some("12pt");
        }
        "rectangle" | "ellipse" => {
            c.kind = if name == "ellipse" {
                Kind::Ellipse
            } else {
                Kind::Rectangle
            };
            (c.width, c.height, c.stroke) = (some("4cm"), some("2cm"), some("1pt"));
        }
        "square" | "circle" => {
            c.kind = if name == "circle" {
                Kind::Circle
            } else {
                Kind::Square
            };
            (c.width, c.stroke) = (some("2cm"), some("1pt"));
        }
        "line" => {
            c.kind = Kind::Line;
            (c.width, c.angle, c.stroke) = (some("4cm"), some("0deg"), some("1pt"));
        }
        _ => return None,
    }
    Some(c)
}

fn function(kind: Kind) -> &'static str {
    match kind {
        Kind::Box => "block",
        Kind::Columns => "grid",
        Kind::Divider | Kind::Line => "line",
        Kind::Spacer => "v",
        Kind::Rectangle => "rect",
        Kind::Square => "square",
        Kind::Circle => "circle",
        Kind::Ellipse => "ellipse",
    }
}

fn stroke(component: &Component) -> Option<String> {
    let thickness = component.stroke.as_ref()?;
    let paint = component.stroke_color.as_deref().unwrap_or("#000000");
    let dash = component
        .stroke_style
        .as_ref()
        .map_or(String::new(), |d| format!(", dash: {}", quoted(d)));
    Some(format!(
        "stroke: (paint: rgb({}), thickness: {thickness}{dash})",
        quoted(paint)
    ))
}

fn named(out: &mut Vec<String>, name: &str, value: &Option<String>) {
    if let Some(value) = value {
        out.push(format!("{name}: {value}"));
    }
}

fn write(c: &Component) -> String {
    let mut args = Vec::new();
    match c.kind {
        Kind::Box => {
            named(&mut args, "width", &c.width);
            named(&mut args, "height", &c.height);
            args.extend(stroke(c));
            named(&mut args, "radius", &c.radius);
            if let Some(fill) = &c.fill {
                args.push(format!("fill: rgb({})", quoted(fill)));
            }
            named(&mut args, "inset", &c.inset);
            named(&mut args, "above", &c.above);
            named(&mut args, "below", &c.below);
            let body = c.bodies.first().map_or("", String::as_str);
            format!("#block({})[{body}]", args.join(", "))
        }
        Kind::Columns => {
            args.push(format!("columns: ({})", c.widths.join(", ")));
            named(&mut args, "gutter", &c.gutter);
            args.extend(c.bodies.iter().map(|body| format!("[{body}]")));
            format!("#grid({})", args.join(", "))
        }
        Kind::Divider => {
            named(&mut args, "length", &c.width);
            args.extend(stroke(c));
            format!("#line({})", args.join(", "))
        }
        Kind::Spacer => format!("#v({})", c.height.as_deref().unwrap_or("12pt")),
        Kind::Line => {
            named(&mut args, "length", &c.width);
            named(&mut args, "angle", &c.angle);
            args.extend(stroke(c));
            wrap(c, format!("line({})", args.join(", ")))
        }
        Kind::Rectangle | Kind::Square | Kind::Circle | Kind::Ellipse => {
            named(&mut args, "width", &c.width);
            named(&mut args, "height", &c.height);
            // Without this a shape with no fill would get a border anyway.
            args.push(stroke(c).unwrap_or_else(|| "stroke: none".into()));
            named(&mut args, "radius", &c.radius);
            if let Some(fill) = &c.fill {
                args.push(format!("fill: rgb({})", quoted(fill)));
            }
            wrap(c, format!("{}({})", function(c.kind), args.join(", ")))
        }
    }
}

/// Places a shape in a line or aligns it.
fn wrap(c: &Component, call: String) -> String {
    match (&c.align, c.inline) {
        (_, true) => format!("#box({call})"),
        (Some(align), false) => format!("#align({align}, {call})"),
        (None, false) => format!("#{call}"),
    }
}

fn share(expr: ast::Expr) -> Option<String> {
    let ast::Expr::Numeric(value) = expr else {
        return None;
    };
    match value.get() {
        (number, ast::Unit::Fr) => Some(format!("{number}fr")),
        _ => None,
    }
}

fn degrees(expr: ast::Expr) -> Option<String> {
    let ast::Expr::Numeric(value) = expr else {
        return None;
    };
    match value.get() {
        (number, ast::Unit::Deg) => Some(format!("{number}deg")),
        _ => None,
    }
}

fn read(call: ast::FuncCall) -> Option<Component> {
    let ast::Expr::Ident(name) = call.callee() else {
        return None;
    };
    let mut items = call.args().items();
    // A shape in a line or aligned.
    let wrapped = match name.as_str() {
        "box" => match (items.next()?, items.next()) {
            (ast::Arg::Pos(ast::Expr::FuncCall(inner)), None) => Some((inner, None, true)),
            _ => return None,
        },
        "align" => match (items.next()?, items.next()?, items.next()) {
            (
                ast::Arg::Pos(ast::Expr::Ident(align)),
                ast::Arg::Pos(ast::Expr::FuncCall(inner)),
                None,
            ) => Some((inner, Some(align.as_str().to_owned()), false)),
            _ => return None,
        },
        _ => None,
    };
    if let Some((inner, align, inline)) = wrapped {
        let mut c = read(inner)?;
        if !c.kind.is_shape() || c.inline || c.align.is_some() {
            return None;
        }
        (c.align, c.inline) = (align, inline);
        return Some(c);
    }
    let mut c = Component {
        kind: match name.as_str() {
            "block" => Kind::Box,
            "grid" => Kind::Columns,
            "line" => Kind::Divider,
            "v" => Kind::Spacer,
            "rect" => Kind::Rectangle,
            "square" => Kind::Square,
            "circle" => Kind::Circle,
            "ellipse" => Kind::Ellipse,
            _ => return None,
        },
        ..Component::default()
    };
    for arg in call.args().items() {
        match arg {
            ast::Arg::Pos(ast::Expr::ContentBlock(content)) => {
                let body = content.body().to_untyped().full_text();
                c.bodies.push(body.to_string());
            }
            ast::Arg::Pos(value) if c.kind == Kind::Spacer => c.height = Some(length(value)?),
            ast::Arg::Named(n) => {
                let value = n.expr();
                use Kind::{Circle, Ellipse, Rectangle, Square};
                match (c.kind, n.name().as_str()) {
                    (Kind::Box | Rectangle | Square | Circle | Ellipse, "width")
                    | (Kind::Divider | Kind::Line, "length") => {
                        c.width = Some(length(value)?);
                    }
                    (Kind::Box | Rectangle | Ellipse, "height") => c.height = Some(length(value)?),
                    (Kind::Box, "inset") => c.inset = Some(length(value)?),
                    (Kind::Box | Rectangle | Square, "radius") => c.radius = Some(length(value)?),
                    (Kind::Box | Rectangle | Square | Circle | Ellipse, "fill") => {
                        c.fill = Some(colour(value)?);
                    }
                    // A line with an angle is a shape; without one, a divider.
                    (Kind::Divider, "angle") => {
                        c.angle = Some(degrees(value)?);
                        c.kind = Kind::Line;
                    }
                    (Rectangle | Square | Circle | Ellipse, "stroke")
                        if matches!(value, ast::Expr::None(_)) => {}
                    (Kind::Box, "above") => c.above = Some(length(value)?),
                    (Kind::Box, "below") => c.below = Some(length(value)?),
                    (Kind::Box | Kind::Divider | Kind::Line, "stroke")
                    | (Rectangle | Square | Circle | Ellipse, "stroke") => {
                        (c.stroke, c.stroke_color, c.stroke_style) = read_stroke(value)?;
                    }
                    (Kind::Columns, "gutter") => c.gutter = Some(length(value)?),
                    (Kind::Columns, "columns") => {
                        let ast::Expr::Array(array) = value else {
                            return None;
                        };
                        for item in array.items() {
                            let ast::ArrayItem::Pos(item) = item else {
                                return None;
                            };
                            c.widths.push(share(item)?);
                        }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    let complete = match c.kind {
        Kind::Box => c.bodies.len() == 1 && c.width.is_some(),
        Kind::Columns => c.widths.len() > 1 && c.widths.len() == c.bodies.len(),
        Kind::Divider => c.bodies.is_empty() && c.width.is_some(),
        Kind::Spacer => c.bodies.is_empty() && c.height.is_some(),
        _ => c.bodies.is_empty() && c.width.is_some(),
    };
    complete.then_some(c)
}

/// A component in a text: its source and where the text inside it is.
pub(crate) struct Found {
    pub range: Range<usize>,
    pub component: Component,
    pub contents: Vec<Range<usize>>,
}

/// Every component written the Studio's way, outer ones first.
pub(crate) fn all(text: &str) -> Vec<Found> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<Found>) {
        if let Some(call) = node.get().cast::<ast::FuncCall>()
            && let Some(component) = read(call)
            && let Some(start) = node.offset().checked_sub(1)
            && text.get(start..node.range().end) == Some(write(&component).as_str())
        {
            let contents = node
                .children()
                .filter(|c| c.kind() == SyntaxKind::Args)
                .flat_map(|args| args.children().collect::<Vec<_>>())
                .filter(|c| c.kind() == SyntaxKind::ContentBlock)
                .map(|c| c.offset() + 1..c.range().end - 1)
                .collect();
            out.push(Found {
                range: start..node.range().end,
                component,
                contents,
            });
            // The call inside an aligned or boxed shape is the same shape.
            if out.last().is_some_and(|f| f.component.kind.is_shape()) {
                return;
            }
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    // Most documents have none, and this runs on every keystroke.
    let starts = [
        "#block(width",
        "#grid(columns",
        "#line(length",
        "#v(",
        "#rect(",
        "#square(",
        "#circle(",
        "#ellipse(",
        "#align(",
        "#box(",
    ];
    if starts.iter().any(|start| text.contains(start)) {
        let source = Source::detached(text);
        walk(&LinkedNode::new(source.root()), text, &mut out);
    }
    out
}

/// The outermost text inside a component or table cell that holds all of
/// `from..to`.
pub(crate) fn content_at(text: &str, from: usize, to: usize) -> Option<Range<usize>> {
    all(text)
        .into_iter()
        .flat_map(|found| found.contents)
        .chain(
            table::all(text)
                .iter()
                .flat_map(|found| found.cells().map(|c| c.body).collect::<Vec<_>>()),
        )
        .chain(crate::condition::contents(text))
        .filter(|r| r.start <= from && to <= r.end)
        .max_by_key(|r| r.len())
}

/// The component the caret is in, or the divider or spacer just before it.
pub fn component_at(text: &str, at: usize) -> Option<(usize, Component)> {
    let mut found = all(text);
    // A block that only sets a table's width is part of the table.
    found.retain(|f| !f.contents.first().is_some_and(|c| table::is_table(text, c)));
    let inside = found
        .iter()
        .rposition(|f| f.contents.iter().any(|r| r.start <= at && at <= r.end));
    if let Some(index) = inside {
        let f = found.swap_remove(index);
        return Some((f.range.start, f.component));
    }
    before(text, at).map(|f| (f.range.start, f.component))
}

/// The divider or spacer with only blank space between it and `at`.
fn before(text: &str, at: usize) -> Option<Found> {
    let end = text.get(..at)?.trim_end().len();
    all(text).into_iter().find(|f| {
        let touches = if f.component.inline {
            f.range.end == at || f.range.end + 1 == at && text[f.range.end..].starts_with(';')
        } else {
            f.range.end == end
        };
        f.contents.is_empty() && touches
    })
}

fn valid(c: &Component) -> bool {
    const SIZES: [&str; 5] = ["cm", "mm", "in", "pt", "%"];
    let hex = |value: &Option<String>| {
        value.as_deref().is_none_or(|c| {
            c.strip_prefix('#')
                .is_some_and(|d| d.len() == 6 && d.chars().all(|d| d.is_ascii_hexdigit()))
        })
    };
    measure(&c.width, &SIZES, false)
        && measure(&c.height, &SIZES, false)
        && measure(&c.stroke, &["pt"], false)
        && [&c.inset, &c.radius, &c.above, &c.below, &c.gutter]
            .iter()
            .all(|v| measure(v, &["pt"], true))
        && hex(&c.stroke_color)
        && hex(&c.fill)
        && c.stroke_style
            .as_deref()
            .is_none_or(|s| ["dashed", "dotted"].contains(&s))
        && c.angle.as_deref().is_none_or(|a| {
            a.strip_suffix("deg")
                .and_then(|n| n.parse::<f64>().ok())
                .is_some_and(|n| (-360.0..=360.0).contains(&n))
        })
        && c.align
            .as_deref()
            .is_none_or(|a| ["left", "center", "right"].contains(&a))
        && c.widths
            .iter()
            .all(|w| measure(&Some(w.clone()), &["fr"], false))
}

impl Document {
    /// Inserts, changes or removes a component. Returns what to select.
    pub fn component(&mut self, op: &ComponentOp) -> Result<(usize, usize), EditError> {
        let eol = self.line_ending();
        match op {
            ComponentOp::Insert { at, name } => {
                let at = *at;
                if !self.text().is_char_boundary(at) {
                    return Err(EditError::InvalidOffset);
                }
                // Cells hold text and what goes in a line of it.
                if table::table_at(self.text(), at).is_some() {
                    return Err(EditError::Protected);
                }
                if let Some(region) = header::region_at(self.text(), at, at) {
                    let start = region.start;
                    let inner = ComponentOp::Insert {
                        at: at - start,
                        name: name.clone(),
                    };
                    return self
                        .within(region, at, false, |sub| {
                            let (from, to) = sub.component(&inner)?;
                            Ok(((from, to), to))
                        })
                        .map(|(from, to)| (from + start, to + start));
                }
                let component = preset(name).ok_or(EditError::Protected)?;
                let mut written = write(&component);
                // The placeholder is selected so that typing replaces it.
                let placeholder = component
                    .bodies
                    .first()
                    .and_then(|body| Some((written.find(&format!("[{body}]"))? + 1, body.len())));
                let before = self.text()[..at].trim_end().len();
                let after = self.text().len() - self.text()[at..].trim_start().len();
                let gap = eol.repeat(2);
                let mut start = before;
                if before > 0 {
                    written.insert_str(0, &gap);
                    start += gap.len();
                }
                written.push_str(&gap);
                let drawn = component.kind.is_shape();
                let selected = match placeholder {
                    Some((offset, length)) => (start + offset, start + offset + length),
                    None if drawn => (start, start + write(&component).len()),
                    None => {
                        let end = before + written.len();
                        (end, end)
                    }
                };
                self.splice(before..after.max(before), written, at, selected.1)?;
                Ok(selected)
            }
            ComponentOp::Change { at, component } => {
                let found = all(self.text())
                    .into_iter()
                    .find(|f| f.range.start == *at)
                    .ok_or(EditError::Protected)?;
                let mut next = (**component).clone();
                if next.kind != found.component.kind || !valid(&next) {
                    return Err(EditError::Protected);
                }
                next.bodies = found.component.bodies;
                if next.kind == Kind::Columns {
                    let count = next.widths.len();
                    if count < 2 {
                        return Err(EditError::Protected);
                    }
                    // Text from removed columns joins the last one that stays.
                    while next.bodies.len() > count {
                        let extra = next.bodies.pop().unwrap_or_default();
                        if let Some(last) = next.bodies.last_mut() {
                            *last = format!("{last}{}{extra}", eol.repeat(2));
                        }
                    }
                    while next.bodies.len() < count {
                        next.bodies
                            .push(format!("Column {}", next.bodies.len() + 1));
                    }
                }
                if next.inline {
                    next.align = None;
                }
                let mut written = write(&next);
                let start = found.range.start;
                let end = start + written.len();
                // The caret stays in the text, so the settings stay in view.
                let inside = all(&written)
                    .first()
                    .and_then(|f| f.contents.last())
                    .map(|body| start + body.end);
                // What follows must not be read as part of the expression.
                let joins = |c: char| c.is_alphanumeric() || "_-.([".contains(c);
                if next.inline && self.text()[found.range.end..].starts_with(joins) {
                    written.push(';');
                }
                self.splice(found.range, written, *at, end)?;
                // Something drawn on the page stays selected.
                Ok(if next.kind.is_drawn() {
                    (start, end)
                } else {
                    let cursor = inside.unwrap_or(end);
                    (cursor, cursor)
                })
            }
            ComponentOp::Remove { at, keep } => {
                let found = all(self.text())
                    .into_iter()
                    .find(|f| f.range.start == *at)
                    .ok_or(EditError::Protected)?;
                if found.component.inline {
                    let mut range = found.range;
                    if self.text()[range.end..].starts_with(';') {
                        range.end += 1;
                    }
                    let start = range.start;
                    self.splice(range, String::new(), start, start)?;
                    return Ok((start, start));
                }
                let gap = eol.repeat(2);
                let mut kept = String::new();
                if *keep {
                    kept = found.component.bodies.join(&gap);
                }
                let before = self.text()[..found.range.start].trim_end().len();
                let after = self.text().len() - self.text()[found.range.end..].trim_start().len();
                let mut written = String::new();
                if before > 0 && !(kept.is_empty() && after == self.text().len()) {
                    written.push_str(&gap);
                }
                let cursor = before + written.len();
                if !kept.is_empty() {
                    written.push_str(&kept);
                    if after < self.text().len() {
                        written.push_str(&gap);
                    }
                }
                self.splice(before..after, written, cursor, cursor)?;
                Ok((cursor, cursor))
            }
        }
    }

    /// Backspace that takes a whole component: just after a divider or spacer,
    /// or inside a box with no text left.
    pub(crate) fn backspace_component(&mut self, at: usize) -> Option<Result<usize, EditError>> {
        let start = match before(self.text(), at) {
            Some(found) => found.range.start,
            None => {
                all(self.text())
                    .into_iter()
                    .rfind(|f| {
                        f.component.kind == Kind::Box && f.contents.first() == Some(&(at..at))
                    })?
                    .range
                    .start
            }
        };
        let op = ComponentOp::Remove {
            at: start,
            keep: false,
        };
        Some(self.component(&op).map(|(cursor, _)| cursor))
    }
}
