//! Paragraph formatting and lists. A paragraph's settings are the `block`,
//! `pad`, `align` and `par` calls around it; lists are Typst's own markup.

use crate::header;
use std::ops::Range;

use serde::Deserialize;
use typst_syntax::ast::{self, AstNode};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::format::Styles;

/// The wrapper functions, outermost first.
const WRAPPERS: [&str; 4] = ["block", "pad", "align", "par"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ListKind {
    Bullet,
    Number,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ParagraphOp {
    /// Sets or removes one of `align`, `leading`, `above`, `below`, `left`,
    /// `right`, `first`, `hanging`, `keep`, `next` or `break`.
    Set {
        style: String,
        value: Option<String>,
    },
    /// Makes the lines a list, or plain text again if they already are one.
    List { kind: ListKind },
    /// Moves list items in or out by one level.
    Level { by: i8 },
    /// Applies a named style, replacing the one the paragraph has.
    Style { id: String },
    /// Numbers the list from `start`, or on from the list before it.
    Number { start: Option<u64> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Wrapper {
    name: String,
    args: Vec<(String, String)>,
}

/// One line of a unit: a paragraph, heading or list item.
#[derive(Debug, Clone)]
struct Line {
    indent: usize,
    /// `-`, `+`, `3.` or a run of `=`.
    marker: Option<String>,
    content: String,
    old: Range<usize>,
}

impl Line {
    fn list(&self) -> Option<ListKind> {
        match self.marker.as_deref()? {
            "-" => Some(ListKind::Bullet),
            marker if marker.starts_with('=') => None,
            _ => Some(ListKind::Number),
        }
    }
}

/// A paragraph, heading or run of list items with its settings.
#[derive(Debug, Clone)]
struct Unit {
    wrappers: Vec<Wrapper>,
    lines: Vec<Line>,
}

/// A part of the top level that is rewritten as a whole.
struct Outer {
    range: Range<usize>,
    units: Vec<Unit>,
    /// The `#pagebreak` before this part.
    page_break: Option<Range<usize>>,
}

fn is_item(kind: SyntaxKind) -> bool {
    matches!(kind, SyntaxKind::ListItem | SyntaxKind::EnumItem)
}

/// Style calls go outside the others, so that direct formatting wins.
fn rank(name: &str) -> Option<usize> {
    match name.starts_with("style-") {
        true => Some(0),
        false => WRAPPERS.iter().position(|w| *w == name).map(|p| p + 1),
    }
}

/// A node with the `#` that starts it, if it is code.
struct Part<'a> {
    node: LinkedNode<'a>,
    range: Range<usize>,
}

fn call_name(node: &LinkedNode) -> Option<String> {
    let call = node.get().cast::<ast::FuncCall>()?;
    Some(call.callee().to_untyped().full_text().to_string())
}

/// Groups markup into paragraphs, headings and lists, and finds page breaks.
fn parts<'a>(markup: &LinkedNode<'a>) -> Vec<(Vec<Part<'a>>, Option<Range<usize>>)> {
    let mut groups = Vec::new();
    let mut current: Vec<Part> = Vec::new();
    let mut page_break = None;
    let mut children = markup.children();
    while let Some(child) = children.next() {
        let mut range = child.range();
        let mut node = child;
        if node.kind() == SyntaxKind::Hash
            && let Some(expr) = children.next()
        {
            range.end = expr.range().end;
            node = expr;
        }
        let rule = matches!(
            node.kind(),
            SyntaxKind::SetRule
                | SyntaxKind::ShowRule
                | SyntaxKind::LetBinding
                | SyntaxKind::ModuleImport
                | SyntaxKind::ModuleInclude
                | SyntaxKind::LineComment
                | SyntaxKind::BlockComment
        );
        let breaks = call_name(&node).as_deref() == Some("pagebreak");
        let alone = node.kind() == SyntaxKind::Heading;
        // A list and the text around it are separate paragraphs.
        let turn = current
            .iter()
            .rev()
            .find(|p| p.node.kind() != SyntaxKind::Space)
            .is_some_and(|p| {
                node.kind() != SyntaxKind::Space && is_item(p.node.kind()) != is_item(node.kind())
            });
        if node.kind() == SyntaxKind::Parbreak || rule || breaks || alone || turn {
            if !current.is_empty() {
                groups.push((std::mem::take(&mut current), page_break.take()));
            }
            if breaks {
                page_break = Some(range);
            } else if rule {
                page_break = None;
            } else if alone {
                groups.push((vec![Part { node, range }], page_break.take()));
            } else if turn && node.kind() != SyntaxKind::Parbreak {
                current.push(Part { node, range });
            }
        } else {
            current.push(Part { node, range });
        }
    }
    if !current.is_empty() {
        groups.push((current, page_break.take()));
    }
    for (parts, _) in &mut groups {
        while parts
            .last()
            .is_some_and(|p| p.node.kind() == SyntaxKind::Space)
        {
            parts.pop();
        }
        let blank = parts
            .iter()
            .take_while(|p| p.node.kind() == SyntaxKind::Space)
            .count();
        parts.drain(..blank);
    }
    groups.retain(|g| !g.0.is_empty());
    groups
}

/// The wrapper call and its content, if a group is exactly one of them.
fn wrapper<'a>(parts: &[Part<'a>]) -> Option<(Wrapper, LinkedNode<'a>)> {
    let [part] = parts else { return None };
    let call = part.node.get().cast::<ast::FuncCall>()?;
    let name = call_name(&part.node)?;
    rank(&name)?;
    let source = |node: &typst_syntax::SyntaxNode| node.full_text().to_string();
    let mut args = Vec::new();
    let mut blocks = 0;
    for arg in call.args().items() {
        match arg {
            ast::Arg::Pos(ast::Expr::ContentBlock(_)) => blocks += 1,
            ast::Arg::Pos(expr) => args.push((String::new(), source(expr.to_untyped()))),
            ast::Arg::Named(named) => args.push((
                named.name().as_str().into(),
                source(named.expr().to_untyped()),
            )),
            ast::Arg::Spread(_) => return None,
        }
    }
    // A block with a width is a container, not a paragraph's settings.
    if name == "block" && args.iter().any(|(name, _)| name == "width") {
        return None;
    }
    let list = part
        .node
        .children()
        .find(|c| c.kind() == SyntaxKind::Args)?;
    let block = list
        .children()
        .find(|c| c.kind() == SyntaxKind::ContentBlock)?;
    let markup = block.children().find(|c| c.kind() == SyntaxKind::Markup)?;
    // Only a wrapper around one paragraph or list can be written out again.
    // Rules, page breaks and further paragraphs would be lost or split apart.
    let inner = self::parts(&markup);
    let simple = inner.len() <= 1
        && markup.children().all(|c| {
            !matches!(
                c.kind(),
                SyntaxKind::Parbreak | SyntaxKind::SetRule | SyntaxKind::ShowRule
            ) && !matches!(
                c.kind(),
                SyntaxKind::LetBinding
                    | SyntaxKind::ModuleImport
                    | SyntaxKind::ModuleInclude
                    | SyntaxKind::LineComment
                    | SyntaxKind::BlockComment
            ) && call_name(&c).as_deref() != Some("pagebreak")
        });
    // A style with arguments is not one of ours to move.
    let plain = !name.starts_with("style-") || args.is_empty();
    (blocks == 1 && simple && plain).then_some((Wrapper { name, args }, markup))
}

/// The list items of a group in order, with nesting as indentation.
fn items(node: &LinkedNode, text: &str, out: &mut Vec<Line>) {
    let marker = node.children().next();
    let Some(marker) = marker else { return };
    let start = node.range().start;
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..start];
    let indent = if before.trim().is_empty() {
        before.len()
    } else {
        0
    };
    let body = node.children().find(|c| c.kind() == SyntaxKind::Markup);
    let mut content = body.as_ref().map_or(start..start, |b| b.range());
    // In an empty item the caret sits after the marker's space.
    if text[content.clone()].trim().is_empty() {
        let after = marker.range().end;
        let at = after + usize::from(text[after..].starts_with(' '));
        content = at..at;
    }
    let nested: Vec<_> = body
        .iter()
        .flat_map(|b| b.children())
        .filter(|c| is_item(c.kind()))
        .collect();
    if let Some(first) = nested.first() {
        content.end = first.range().start.max(content.start);
    }
    let slice = text[content.clone()].trim_end();
    out.push(Line {
        indent,
        marker: Some(marker.get().full_text().to_string()),
        content: slice.to_owned(),
        old: content.start..content.start + slice.len(),
    });
    for child in nested {
        items(&child, text, out);
    }
}

/// Turns a group into units, looking inside paragraph wrappers.
fn units(parts: &[Part], wrappers: &[Wrapper], text: &str, out: &mut Vec<Unit>) {
    if let Some((outer, markup)) = wrapper(parts) {
        let wrappers = [wrappers, &[outer]].concat();
        let inner = self::parts(&markup);
        if inner.is_empty() {
            let at = markup.range().start;
            out.push(Unit {
                wrappers,
                lines: vec![Line {
                    indent: 0,
                    marker: None,
                    content: String::new(),
                    old: at..at,
                }],
            });
            return;
        }
        for (inner, _) in inner {
            units(&inner, &wrappers, text, out);
        }
        return;
    }
    let first = &parts[0];
    let whole = first.range.start..parts.last().map_or(first.range.end, |p| p.range.end);
    let mut lines = Vec::new();
    if is_item(first.node.kind()) {
        for part in parts.iter().filter(|p| is_item(p.node.kind())) {
            items(&part.node, text, &mut lines);
        }
    } else if first.node.kind() == SyntaxKind::Heading {
        let marker = first.node.children().next();
        let body = first
            .node
            .children()
            .find(|c| c.kind() == SyntaxKind::Markup);
        let range = body.map_or(whole.end..whole.end, |b| b.range());
        lines.push(Line {
            indent: 0,
            marker: marker.map(|m| m.get().full_text().to_string()),
            content: text[range.clone()].to_owned(),
            old: range,
        });
    } else {
        lines.push(Line {
            indent: 0,
            marker: None,
            content: text[whole.clone()].to_owned(),
            old: whole,
        });
    }
    out.push(Unit {
        wrappers: wrappers.to_vec(),
        lines,
    });
}

fn read(source: &Source) -> Vec<Outer> {
    let text = source.text();
    parts(&LinkedNode::new(source.root()))
        .into_iter()
        .map(|(group, page_break)| {
            let mut found = Vec::new();
            units(&group, &[], text, &mut found);
            let start = group[0].range.start;
            let end = group.last().map_or(start, |p| p.range.end);
            // A list item's range can run into the blank lines after it.
            let mut end = start + text[start..end].trim_end().len();
            // The space of an empty item belongs to it.
            let empty = found.iter().any(|u| {
                u.lines.last().is_some_and(|l| {
                    l.marker.is_some() && l.content.is_empty() && l.old.start > end
                })
            });
            if empty {
                end += 1;
            }
            Outer {
                range: start..end,
                units: found,
                page_break,
            }
        })
        .collect()
}

fn touches(range: &Range<usize>, from: usize, to: usize) -> bool {
    if from == to {
        range.start <= from && from <= range.end
    } else {
        range.start < to && from < range.end
    }
}

/// The lines a selection is in. A marker belongs to its line.
fn selected(line: &Line, from: usize, to: usize) -> bool {
    let mark = line.marker.as_ref().map_or(0, |m| m.len() + 1);
    touches(
        &(line.old.start.saturating_sub(mark)..line.old.end),
        from,
        to,
    )
}

impl Unit {
    fn selected(&self, from: usize, to: usize) -> bool {
        self.lines.iter().any(|l| selected(l, from, to))
    }

    fn arg(&self, function: &str, name: &str) -> Option<&str> {
        let wrapper = self.wrappers.iter().rev().find(|w| w.name == function)?;
        let arg = wrapper.args.iter().find(|a| a.0 == name)?;
        Some(&arg.1)
    }

    /// The settings in the terms the ribbon uses.
    fn styles(&self) -> Styles {
        let mut styles = Styles::new();
        let mut put = |key: &str, value: Option<String>| {
            if let Some(value) = value {
                styles.insert(key.into(), value);
            }
        };
        let measure = |source: Option<&str>, unit: &str| {
            let number = source?.strip_suffix(unit)?;
            number.parse::<f64>().ok().map(|_| number.to_owned())
        };
        let flag = |source: Option<&str>, wanted: &str| (source == Some(wanted)).then(String::new);
        let align = self.arg("align", "");
        put(
            "align",
            match align {
                Some("left" | "center" | "right") => align.map(str::to_owned),
                _ => flag(self.arg("par", "justify"), "true").map(|_| "justify".into()),
            },
        );
        put("leading", measure(self.arg("par", "leading"), "em"));
        put("above", measure(self.arg("block", "above"), "pt"));
        put("below", measure(self.arg("block", "below"), "pt"));
        put("left", measure(self.arg("pad", "left"), "cm"));
        put("right", measure(self.arg("pad", "right"), "cm"));
        put("hanging", measure(self.arg("par", "hanging-indent"), "cm"));
        let first = self.arg("par", "first-line-indent").and_then(|source| {
            source
                .strip_prefix("(amount: ")
                .and_then(|s| s.strip_suffix(", all: true)"))
                .or(Some(source))
        });
        put("first", measure(first, "cm"));
        put("keep", flag(self.arg("block", "breakable"), "false"));
        put("next", flag(self.arg("block", "sticky"), "true"));
        let marker = self.lines.first().and_then(|l| l.marker.as_deref());
        let style = match self.wrappers.iter().find(|w| w.name.starts_with("style-")) {
            Some(wrapper) => wrapper.name["style-".len()..].to_owned(),
            None => match marker.filter(|m| m.starts_with('=')) {
                Some(marker) => format!("heading-{}", marker.len()),
                None => "normal".into(),
            },
        };
        put("style", Some(style));
        if let Some(kind) = self.lines.first().and_then(Line::list) {
            let name = match kind {
                ListKind::Bullet => "bullet",
                ListKind::Number => "number",
            };
            put("list", Some(name.into()));
        }
        styles
    }

    fn put_style(&mut self, id: &str) {
        self.wrappers.insert(
            0,
            Wrapper {
                name: format!("style-{id}"),
                args: Vec::new(),
            },
        );
    }

    /// Changes one argument of a wrapper, adding or dropping the wrapper.
    fn put(&mut self, function: &str, name: &str, value: Option<String>) {
        let found = self.wrappers.iter().rposition(|w| w.name == function);
        let Some(value) = value else {
            if let Some(index) = found {
                let args = &mut self.wrappers[index].args;
                let before = args.len();
                args.retain(|a| a.0 != name);
                if args.is_empty() && before > 0 {
                    self.wrappers.remove(index);
                }
            }
            return;
        };
        let index = found.unwrap_or_else(|| {
            let at = self
                .wrappers
                .iter()
                .position(|w| rank(&w.name) > rank(function))
                .unwrap_or(self.wrappers.len());
            self.wrappers.insert(
                at,
                Wrapper {
                    name: function.into(),
                    args: Vec::new(),
                },
            );
            at
        });
        let args = &mut self.wrappers[index].args;
        match args.iter_mut().find(|a| a.0 == name) {
            Some(arg) => arg.1 = value,
            None => args.push((name.into(), value)),
        }
    }

    /// Applies a setting. Only plain numbers reach the source.
    fn set(&mut self, style: &str, value: Option<&str>) -> Option<()> {
        let number = |low: f64, high: f64, unit: &str| -> Option<Option<String>> {
            let Some(value) = value else {
                return Some(None);
            };
            let n: f64 = value.parse().ok()?;
            (low..=high)
                .contains(&n)
                .then(|| Some(format!("{n}{unit}")))
        };
        let flag = |on: &str| value.map(|_| on.to_owned());
        match style {
            "align" => {
                let align = match value {
                    None | Some("justify" | "left") => None,
                    Some(side @ ("center" | "right")) => Some(side.to_owned()),
                    Some(_) => return None,
                };
                self.put("align", "", align);
                let justify = (value == Some("justify")).then(|| "true".into());
                self.put("par", "justify", justify);
            }
            "leading" => self.put("par", "leading", number(0.0, 10.0, "em")?),
            "above" => self.put("block", "above", number(0.0, 500.0, "pt")?),
            "below" => self.put("block", "below", number(0.0, 500.0, "pt")?),
            "left" => self.put("pad", "left", number(0.0, 30.0, "cm")?),
            "right" => self.put("pad", "right", number(0.0, 30.0, "cm")?),
            "first" => {
                let amount = number(0.0, 30.0, "cm")?;
                let value = amount.map(|a| format!("(amount: {a}, all: true)"));
                self.put("par", "first-line-indent", value);
            }
            "hanging" => self.put("par", "hanging-indent", number(0.0, 30.0, "cm")?),
            "keep" => self.put("block", "breakable", flag("false")),
            "next" => self.put("block", "sticky", flag("true")),
            _ => return None,
        }
        Some(())
    }
}

/// Writes a unit and records where each line's content went.
fn write(unit: &Unit, eol: &str, out: &mut String, moved: &mut Vec<(Range<usize>, usize)>) {
    let block = unit.lines.len() > 1 || unit.lines.iter().any(|l| l.marker.is_some());
    let multiline = block || unit.lines.iter().any(|l| l.content.contains('\n'));
    for wrapper in &unit.wrappers {
        let args: Vec<_> = wrapper
            .args
            .iter()
            .map(|(name, value)| match name.as_str() {
                "" => value.clone(),
                _ => format!("{name}: {value}"),
            })
            .collect();
        out.push('#');
        out.push_str(&wrapper.name);
        if !args.is_empty() {
            out.push_str(&format!("({})", args.join(", ")));
        }
        out.push('[');
        // Markers only work at the start of a line.
        if multiline {
            out.push_str(eol);
        }
    }
    for (index, line) in unit.lines.iter().enumerate() {
        if index > 0 {
            out.push_str(eol);
        }
        out.push_str(&" ".repeat(line.indent));
        if let Some(marker) = &line.marker {
            out.push_str(marker);
            out.push(' ');
        }
        moved.push((line.old.clone(), out.len()));
        out.push_str(&line.content);
    }
    for _ in &unit.wrappers {
        // A final `\` would swallow the bracket.
        if multiline {
            out.push_str(eol);
        } else if out.ends_with('\\') && !out.ends_with("\\\\") {
            out.push(' ');
        }
        out.push(']');
    }
}

fn plain_list(unit: &Unit) -> bool {
    unit.wrappers.is_empty() && unit.lines.first().is_some_and(|l| l.list().is_some())
}

/// Continuation lines move with the marker they belong to.
fn reindent(content: &str, by: isize) -> String {
    let mut lines = content.split('\n');
    let mut out = lines.next().unwrap_or_default().to_owned();
    for line in lines {
        let spaces = line.len() - line.trim_start_matches(' ').len();
        out.push('\n');
        out.push_str(&" ".repeat(spaces.saturating_add_signed(by)));
        out.push_str(&line[spaces..]);
    }
    out
}

/// Settings that all of the selected paragraphs share.
pub fn paragraph_styles(text: &str, from: usize, to: usize) -> Styles {
    // A header or footer is read on its own.
    if let Some(region) = header::region_at(text, from, to) {
        return paragraph_styles(
            &text[region.clone()],
            from - region.start,
            to - region.start,
        );
    }
    let outers = read(&Source::detached(text));
    let mut common: Option<Styles> = None;
    for outer in &outers {
        for unit in outer.units.iter().filter(|u| u.selected(from, to)) {
            let mut styles = unit.styles();
            if outer.page_break.is_some() {
                styles.insert("break".into(), String::new());
            }
            match &mut common {
                Some(common) => common.retain(|k, v| styles.get(k) == Some(v)),
                None => common = Some(styles),
            }
        }
    }
    common.unwrap_or_default()
}

pub(crate) struct Laid {
    pub changes: Vec<(Range<usize>, String)>,
    pub selection: (usize, usize),
}

/// The number each numbered item shows, by the start of its content.
fn numbers(outers: &[Outer]) -> Vec<(usize, u64)> {
    let mut out = Vec::new();
    for unit in outers.iter().flat_map(|o| &o.units) {
        let mut counts: Vec<(usize, u64)> = Vec::new();
        for line in &unit.lines {
            if line.list() != Some(ListKind::Number) {
                continue;
            }
            counts.retain(|c| c.0 <= line.indent);
            if counts.last().is_none_or(|c| c.0 < line.indent) {
                counts.push((line.indent, 0));
            }
            let count = counts.last_mut().expect("a level was added");
            let explicit = line.marker.as_deref().and_then(|m| m.strip_suffix('.'));
            count.1 = explicit.and_then(|n| n.parse().ok()).unwrap_or(count.1 + 1);
            out.push((line.old.start, count.1));
        }
    }
    out
}

/// A change that keeps each wrapped paragraph in wrappers of its own.
pub(crate) struct Split {
    pub range: Range<usize>,
    pub text: String,
    pub cursor: usize,
}

/// The wrapped paragraph that holds `at`, if it is one that can be rewritten.
fn wrapped(outers: &[Outer], at: usize) -> Option<(usize, &Unit, &Line)> {
    outers.iter().enumerate().find_map(|(index, outer)| {
        let [unit] = outer.units.as_slice() else {
            return None;
        };
        let [line] = unit.lines.as_slice() else {
            return None;
        };
        let inside = line.old.start <= at && at <= line.old.end;
        (inside && !unit.wrappers.is_empty() && line.list().is_none())
            .then_some((index, unit, line))
    })
}

/// Enter in a wrapped paragraph. At its end the next one keeps the settings but
/// not the named style; `None` means there is no wrapper here.
pub(crate) fn split(source: &Source, at: usize, eol: &str) -> Option<Split> {
    let outers = read(source);
    let (index, unit, line) = wrapped(&outers, at)?;
    let outer = &outers[index].range;
    let gap = eol.repeat(2);
    let empty = |wrappers: Vec<Wrapper>| {
        let unit = Unit {
            wrappers,
            lines: vec![Line {
                indent: 0,
                marker: None,
                content: String::new(),
                old: 0..0,
            }],
        };
        let (mut text, mut places) = (String::new(), Vec::new());
        write(&unit, eol, &mut text, &mut places);
        (text, places[0].1)
    };
    let direct: Vec<_> = unit
        .wrappers
        .iter()
        .filter(|w| !w.name.starts_with("style-"))
        .cloned()
        .collect();
    Some(if at >= line.old.end {
        let (next, inside) = match direct.is_empty() {
            true => (String::new(), 0),
            false => empty(direct),
        };
        Split {
            range: outer.end..outer.end,
            cursor: outer.end + gap.len() + inside,
            text: format!("{gap}{next}"),
        }
    } else if at == line.old.start {
        // An empty paragraph goes above, and the caret stays with the words.
        let (above, _) = empty(unit.wrappers.clone());
        let text = format!("{above}{gap}");
        Split {
            range: outer.start..outer.start,
            cursor: at + text.len(),
            text,
        }
    } else {
        let closing = "]".repeat(unit.wrappers.len());
        let (opened, inside) = empty(unit.wrappers.clone());
        let opening = &opened[..inside];
        let text = format!("{closing}{gap}{opening}");
        Split {
            range: at..at,
            cursor: at + text.len(),
            text,
        }
    })
}

/// Backspace in an empty wrapped paragraph removes it with its wrappers.
pub(crate) fn remove_empty(source: &Source, at: usize) -> Option<Split> {
    let outers = read(source);
    let (index, _, line) = wrapped(&outers, at)?;
    if !line.old.is_empty() {
        return None;
    }
    let outer = outers[index].range.clone();
    let previous = index.checked_sub(1).map(|i| &outers[i]);
    let (start, cursor) = match previous {
        Some(before) => {
            let end = before.units.last().and_then(|u| u.lines.last());
            (
                before.range.end,
                end.map_or(before.range.end, |l| l.old.end),
            )
        }
        None => (outer.start, outer.start),
    };
    Some(Split {
        range: start..outer.end,
        text: String::new(),
        cursor,
    })
}

pub(crate) fn apply(
    source: &Source,
    from: usize,
    to: usize,
    op: &ParagraphOp,
    eol: &str,
) -> Option<Laid> {
    let text = source.text();
    let mut outers = read(source);
    let numbered = numbers(&outers);
    let touched: Vec<usize> = (0..outers.len())
        .filter(|&i| outers[i].units.iter().any(|u| u.selected(from, to)))
        .collect();
    if touched.is_empty() {
        return None;
    }
    let chosen = |unit: &Unit| {
        unit.lines
            .iter()
            .filter(|l| selected(l, from, to))
            .cloned()
            .collect::<Vec<_>>()
    };
    // Toggling a list off needs every selected line to already be that kind.
    let already = |kind: ListKind| {
        touched.iter().all(|&i| {
            outers[i]
                .units
                .iter()
                .flat_map(chosen)
                .all(|l| l.list() == Some(kind))
        })
    };
    let remove = matches!(op, ParagraphOp::List { kind } if already(*kind));
    let mut first_number = true;

    let mut changes = Vec::new();
    for &index in &touched {
        let outer = &mut outers[index];
        let mut units = Vec::new();
        for mut unit in std::mem::take(&mut outer.units) {
            if !unit.selected(from, to) {
                units.push(unit);
                continue;
            }
            match op {
                ParagraphOp::Set { style, value } if style != "break" => {
                    unit.set(style, value.as_deref())?;
                }
                ParagraphOp::Set { .. } => {}
                ParagraphOp::Style { id } => {
                    unit.wrappers.retain(|w| !w.name.starts_with("style-"));
                    let level = crate::styles::heading_level(id);
                    // A list item cannot be a heading.
                    if level.is_some() && unit.lines.iter().any(|l| l.list().is_some()) {
                        return None;
                    }
                    for line in &mut unit.lines {
                        if line.list().is_some() {
                            continue;
                        }
                        line.marker = level.map(|level| "=".repeat(level.into()));
                        if level.is_some() {
                            line.content = line.content.replace(['\r', '\n'], " ");
                        }
                    }
                    if level.is_none() && id != "normal" {
                        unit.put_style(id);
                    }
                }
                ParagraphOp::List { kind } if !remove => {
                    // With only a caret in a list, its whole level changes.
                    let level = unit
                        .lines
                        .iter()
                        .find(|l| from == to && l.list().is_some() && selected(l, from, to))
                        .map(|l| l.indent);
                    for line in unit.lines.iter_mut().filter(|l| {
                        selected(l, from, to) || (l.list().is_some() && level == Some(l.indent))
                    }) {
                        // Headings are not list items.
                        if line.marker.as_ref().is_some_and(|m| m.starts_with('=')) {
                            continue;
                        }
                        if line.marker.is_none() {
                            line.content =
                                reindent(&line.content.replace("\r\n", "\n"), 2).replace('\n', eol);
                        }
                        let marker = match kind {
                            ListKind::Bullet => "-",
                            ListKind::Number => "+",
                        };
                        line.marker = Some(marker.into());
                    }
                }
                ParagraphOp::List { .. } => {
                    // Each item becomes a paragraph; the rest stay a list.
                    let mut run: Vec<Line> = Vec::new();
                    for mut line in std::mem::take(&mut unit.lines) {
                        if !selected(&line, from, to) {
                            run.push(line);
                            continue;
                        }
                        if !run.is_empty() {
                            units.push(Unit {
                                wrappers: unit.wrappers.clone(),
                                lines: std::mem::take(&mut run),
                            });
                        }
                        line.content = reindent(&line.content, -(line.indent as isize) - 2);
                        line.marker = None;
                        line.indent = 0;
                        units.push(Unit {
                            wrappers: unit.wrappers.clone(),
                            lines: vec![line],
                        });
                    }
                    if !run.is_empty() {
                        unit.lines = run;
                        units.push(unit);
                    }
                    continue;
                }
                ParagraphOp::Level { by } => {
                    let by = isize::from(by.signum()) * 2;
                    let mut previous = None;
                    for line in &mut unit.lines {
                        if selected(line, from, to) && line.list().is_some() {
                            // An item can only sit one level below the one above.
                            let deepest = previous.map_or(0, |p| p + 2);
                            if by < 0 && line.indent == 0 {
                                line.marker = None;
                            } else if by < 0 || line.indent < deepest {
                                line.content = reindent(&line.content, by);
                                line.indent = line.indent.saturating_add_signed(by);
                            }
                        }
                        previous = line.marker.as_ref().map(|_| line.indent);
                    }
                }
                ParagraphOp::Number { start } => {
                    for line in &mut unit.lines {
                        if !first_number
                            || !selected(line, from, to)
                            || line.list() != Some(ListKind::Number)
                        {
                            continue;
                        }
                        first_number = false;
                        let next = start.unwrap_or_else(|| {
                            let before = numbered.iter().rfind(|n| n.0 < line.old.start);
                            before.map_or(1, |n| n.1 + 1)
                        });
                        line.marker = Some(format!("{next}."));
                    }
                }
            }
            units.push(unit);
        }
        outer.units = units;
    }

    let mut moved = Vec::new();
    for &index in &touched {
        let outer = &outers[index];
        let mut written = String::new();
        let mut places = Vec::new();
        for (position, unit) in outer.units.iter().enumerate() {
            if position > 0 {
                let list = plain_list(unit) && plain_list(&outer.units[position - 1]);
                written.push_str(&eol.repeat(if list { 1 } else { 2 }));
            }
            write(unit, eol, &mut written, &mut places);
        }
        let mut range = outer.range.clone();
        if let ParagraphOp::Set { style, value } = op
            && style == "break"
        {
            match (&outer.page_break, value) {
                (None, Some(_)) if index == touched[0] => {
                    let lead = format!("#pagebreak(weak: true){}", eol.repeat(2));
                    for place in &mut places {
                        place.1 += lead.len();
                    }
                    written.insert_str(0, &lead);
                }
                (Some(found), None) => range.start = found.start,
                _ => {}
            }
        }
        // Lists that now touch become one list.
        let joins = index > 0
            && touched.contains(&(index - 1))
            && outers[index - 1].units.last().is_some_and(plain_list)
            && outer.units.first().is_some_and(plain_list)
            && text[outers[index - 1].range.end..range.start]
                .trim()
                .is_empty();
        if joins {
            changes.push((outers[index - 1].range.end..range.start, eol.to_owned()));
        }
        moved.push((changes.len(), places));
        changes.push((range, written));
    }

    // Where an offset inside a line ends up.
    let place = |at: usize| {
        let mut shift = 0isize;
        for (position, (range, written)) in changes.iter().enumerate() {
            let start = range.start.checked_add_signed(shift)?;
            if let Some((_, places)) = moved.iter().find(|m| m.0 == position) {
                for (old, new) in places {
                    let mark = 8.min(old.start - range.start.min(old.start));
                    if old.start.saturating_sub(mark) <= at && at <= old.end {
                        let inside = at.saturating_sub(old.start).min(old.end - old.start);
                        return Some((start + new + inside).min(start + written.len()));
                    }
                }
            }
            shift += written.len() as isize - range.len() as isize;
        }
        at.checked_add_signed(shift)
    };
    let selection = (place(from)?, place(to)?);
    Some(Laid { changes, selection })
}
