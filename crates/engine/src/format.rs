//! Character formatting. A selection is read as a flat list of pieces, each
//! with the formatting wrapped around it; the wrappers are changed and written
//! out again. The pieces themselves keep their source text.

use std::collections::BTreeMap;
use std::ops::Range;

use serde::Deserialize;
use typst_syntax::ast::{self, AstNode};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

/// Properties of text by name, with values such as `#ff0000` or `12`. Switches
/// such as `bold` have an empty value.
pub type Styles = BTreeMap<String, String>;

/// Properties that are on or off, with the function that sets each.
const SWITCHES: [(&str, &str); 7] = [
    ("bold", "strong"),
    ("italic", "emph"),
    ("underline", "underline"),
    ("strike", "strike"),
    ("overline", "overline"),
    ("super", "super"),
    ("sub", "sub"),
];

/// Properties that are arguments of `text`.
const TEXT: [&str; 6] = ["fill", "font", "size", "tracking", "weight", "lang"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Case {
    Upper,
    Lower,
    Title,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum FormatOp {
    /// Switches a property off if all of the selection has it, otherwise on.
    Toggle {
        style: String,
    },
    /// Gives the selection a value, or removes the property.
    Set {
        style: String,
        value: Option<String>,
    },
    Clear,
    Case {
        to: Case,
    },
}

/// One formatting function around a piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layer {
    name: String,
    /// Name and source of each argument. Positional arguments have no name.
    args: Vec<(String, String)>,
}

impl Layer {
    fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            args: Vec::new(),
        }
    }

    /// The call, and whether this is formatting that can be rewritten.
    pub(crate) fn from_call(call: ast::FuncCall) -> Option<Self> {
        let name = call.callee().to_untyped().full_text().to_string();
        let known = name == "text" || name == "highlight" || SWITCHES.iter().any(|s| s.1 == name);
        if !known {
            return None;
        }
        let mut layer = Self::new(&name);
        let mut blocks = 0;
        for arg in call.args().items() {
            let source = |expr: ast::Expr| expr.to_untyped().full_text().to_string();
            match arg {
                ast::Arg::Pos(ast::Expr::ContentBlock(_)) => blocks += 1,
                ast::Arg::Pos(expr) => layer.args.push((String::new(), source(expr))),
                ast::Arg::Named(named) => layer
                    .args
                    .push((named.name().as_str().into(), source(named.expr()))),
                ast::Arg::Spread(_) => return None,
            }
        }
        (blocks == 1).then_some(layer)
    }

    /// The properties this wrapper gives to its content.
    pub(crate) fn styles(&self) -> Styles {
        let mut styles = Styles::new();
        let arg = |name: &str| self.args.iter().find(|a| a.0 == name).map(|a| &a.1);
        if let Some((key, _)) = SWITCHES.iter().find(|s| s.1 == self.name) {
            styles.insert((*key).into(), String::new());
        }
        if self.name == "highlight" {
            let fill = arg("fill").and_then(|source| plain("highlight", source));
            styles.insert("highlight".into(), fill.unwrap_or_default());
        }
        if self.name == "text" {
            for key in TEXT {
                if let Some(value) = arg(key).and_then(|source| plain(key, source)) {
                    styles.insert(key.into(), value);
                }
            }
        }
        styles
    }

    /// The call with `body` as its content.
    pub(crate) fn around(&self, body: &str) -> String {
        format!("{}{body}]", self.opening())
    }

    fn opening(&self) -> String {
        let args: Vec<_> = self
            .args
            .iter()
            .map(|(name, value)| match name.as_str() {
                "" => value.clone(),
                _ => format!("{name}: {value}"),
            })
            .collect();
        match args.is_empty() {
            true => format!("#{}[", self.name),
            false => format!("#{}({})[", self.name, args.join(", ")),
        }
    }

    fn has(&self, style: &str) -> bool {
        match style {
            "highlight" => self.name == "highlight",
            _ if TEXT.contains(&style) => {
                self.name == "text" && self.args.iter().any(|a| a.0 == style)
            }
            _ => SWITCHES.iter().any(|s| s.0 == style && s.1 == self.name),
        }
    }
}

/// The value a user chose, read back from source.
fn plain(style: &str, source: &str) -> Option<String> {
    let quoted = |text: &str| Some(text.strip_prefix('"')?.strip_suffix('"')?.to_owned());
    let value = match style {
        "fill" | "highlight" => quoted(source.strip_prefix("rgb(")?.strip_suffix(')')?)?,
        "size" | "tracking" => source.strip_suffix("pt")?.to_owned(),
        "weight" => quoted(source).unwrap_or_else(|| source.to_owned()),
        _ => quoted(source)?,
    };
    // Only values that can be written again are passed on.
    written(style, &value).map(|_| value)
}

/// The source for a value. `None` rejects anything that is not plain data, so
/// that content from the clipboard can never become code.
pub(crate) fn written(style: &str, value: &str) -> Option<String> {
    let number = |low: f64, high: f64| {
        let n: f64 = value.parse().ok()?;
        (low..=high).contains(&n).then_some(n)
    };
    match style {
        "fill" | "highlight" => {
            let hex = value.strip_prefix('#')?;
            (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
                .then(|| format!("rgb(\"{value}\")"))
        }
        "font" => (!value.is_empty() && !value.contains(['\\', '"', '\n']))
            .then(|| format!("\"{value}\"")),
        "size" => number(1.0, 1000.0).map(|n| format!("{n}pt")),
        "tracking" => number(-20.0, 100.0).map(|n| format!("{n}pt")),
        "weight" => match value {
            "regular" | "medium" | "bold" => Some(format!("\"{value}\"")),
            _ => number(100.0, 900.0).map(|n| format!("{n}")),
        },
        "lang" => ((2..=3).contains(&value.len()) && value.chars().all(|c| c.is_ascii_lowercase()))
            .then(|| format!("\"{value}\"")),
        _ => None,
    }
}

/// The wrapper that gives one property, or `None` for an unusable request.
pub(crate) fn layer(style: &str, value: &str) -> Option<Layer> {
    if let Some((_, name)) = SWITCHES.iter().find(|s| s.0 == style) {
        return Some(Layer::new(name));
    }
    let mut layer = Layer::new(if style == "highlight" {
        "highlight"
    } else {
        "text"
    });
    if style == "highlight" {
        if !value.is_empty() {
            layer.args.push(("fill".into(), written(style, value)?));
        }
    } else if TEXT.contains(&style) {
        layer.args.push((style.into(), written(style, value)?));
    } else {
        return None;
    }
    Some(layer)
}

fn remove(layers: &mut Vec<Layer>, style: &str) {
    if TEXT.contains(&style) {
        for layer in layers.iter_mut().filter(|l| l.name == "text") {
            layer.args.retain(|a| a.0 != style);
        }
        layers.retain(|l| l.name != "text" || !l.args.is_empty());
    } else {
        layers.retain(|l| !l.has(style));
    }
}

#[derive(Debug)]
pub(crate) struct Piece {
    text: String,
    old: Range<usize>,
    layers: Vec<Layer>,
    kind: SyntaxKind,
    selected: bool,
}

impl Piece {
    fn styles(&self) -> Styles {
        self.layers.iter().flat_map(Layer::styles).collect()
    }
}

/// A run of markup that is rewritten as a whole.
struct Segment {
    range: Range<usize>,
    pieces: Vec<Piece>,
}

/// The formatting wrapper written as `#name(..)[..]`, with its content.
fn call_at<'a>(hash: &LinkedNode<'a>) -> Option<(Layer, LinkedNode<'a>, LinkedNode<'a>)> {
    let call = hash.next_sibling_with_trivia()?;
    let layer = Layer::from_call(call.get().cast::<ast::FuncCall>()?)?;
    let args = call.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let block = args
        .children()
        .find(|c| c.kind() == SyntaxKind::ContentBlock)?;
    let markup = block.children().find(|c| c.kind() == SyntaxKind::Markup)?;
    Some((layer, call, markup))
}

fn is_wrapper(node: &LinkedNode) -> bool {
    match node.kind() {
        SyntaxKind::Strong | SyntaxKind::Emph => true,
        SyntaxKind::FuncCall => node
            .get()
            .cast::<ast::FuncCall>()
            .is_some_and(|call| Layer::from_call(call).is_some()),
        _ => false,
    }
}

/// The content of a wrapper is not formatted on its own.
fn inside_wrapper(markup: &LinkedNode) -> bool {
    let mut node = markup.parent();
    while let Some(current) = node {
        match current.kind() {
            SyntaxKind::Args | SyntaxKind::ContentBlock => node = current.parent(),
            _ => return is_wrapper(current),
        }
    }
    false
}

/// The smallest markup that holds the selection and all formatting around it.
fn container<'a>(node: &LinkedNode<'a>, range: &Range<usize>) -> Option<LinkedNode<'a>> {
    for child in node.children() {
        let own = child.range();
        if own.start <= range.start
            && range.end <= own.end
            && let Some(found) = container(&child, range)
        {
            return Some(found);
        }
    }
    let own = node.range();
    (node.kind() == SyntaxKind::Markup
        && own.start <= range.start
        && range.end <= own.end
        && !inside_wrapper(node))
    .then(|| node.clone())
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// The markup found inside a node that formatting cannot wrap whole.
fn inner_markup<'a>(node: &LinkedNode<'a>, out: &mut Vec<LinkedNode<'a>>) {
    for child in node.children() {
        if child.kind() == SyntaxKind::Markup {
            out.push(child);
        } else {
            inner_markup(&child, out);
        }
    }
}

fn flatten(markup: &LinkedNode, layers: &[Layer], out: &mut Vec<Piece>) {
    let mut children = markup.children().peekable();
    while let Some(child) = children.next() {
        let format = match child.kind() {
            SyntaxKind::Strong => Some(Layer::new("strong")),
            SyntaxKind::Emph => Some(Layer::new("emph")),
            _ => None,
        };
        if let Some(format) = format
            && let Some(body) = child.children().find(|c| c.kind() == SyntaxKind::Markup)
        {
            flatten(&body, &[layers, &[format]].concat(), out);
            continue;
        }
        let mut range = child.range();
        let mut text = child.get().full_text().to_string();
        if child.kind() == SyntaxKind::Hash {
            if let Some((format, _, body)) = call_at(&child) {
                children.next();
                flatten(&body, &[layers, &[format]].concat(), out);
                continue;
            }
            if let Some(expr) = children.next() {
                range.end = expr.range().end;
                text.push_str(&expr.get().full_text());
            }
        }
        let mut piece = |text: String, old, kind| {
            out.push(Piece {
                text,
                old,
                layers: layers.to_vec(),
                kind,
                selected: false,
            });
        };
        if child.kind() != SyntaxKind::Text {
            piece(text, range, child.kind());
            continue;
        }
        // A text node spans several words; spaces are handled on their own.
        let mut start = 0;
        while start < text.len() {
            let blank = text[start..].starts_with(char::is_whitespace);
            let end = text[start..]
                .find(|c: char| c.is_whitespace() != blank)
                .map_or(text.len(), |i| start + i);
            let kind = if blank {
                SyntaxKind::Space
            } else {
                SyntaxKind::Text
            };
            let old = range.start + start..range.start + end;
            piece(text[start..end].to_owned(), old, kind);
            start = end;
        }
    }
}

/// Splits markup where formatting cannot continue, and gathers the parts that
/// the selection touches.
fn segments(markup: &LinkedNode, range: &Range<usize>, out: &mut Vec<Segment>) {
    let mut current: Vec<LinkedNode> = Vec::new();
    let flush = |current: &mut Vec<LinkedNode>, out: &mut Vec<Segment>| {
        let Some(first) = current.first() else { return };
        let whole = first.range().start..current.last().map_or(0, |n| n.range().end);
        current.clear();
        if !overlaps(&whole, range) {
            return;
        }
        let mut pieces = Vec::new();
        flatten(markup, &[], &mut pieces);
        pieces.retain(|p| whole.start <= p.old.start && p.old.end <= whole.end);
        out.push(Segment {
            range: whole,
            pieces,
        });
    };
    let mut children = markup.children().peekable();
    while let Some(child) = children.next() {
        let mut nodes = vec![child.clone()];
        let code = child.kind() == SyntaxKind::Hash && call_at(&child).is_none();
        if child.kind() == SyntaxKind::Hash
            && let Some(expr) = children.next()
        {
            nodes.push(expr);
        }
        let whole = child.range().start..nodes.last().map_or(0, |n| n.range().end);
        let block = matches!(
            child.kind(),
            SyntaxKind::Heading
                | SyntaxKind::ListItem
                | SyntaxKind::EnumItem
                | SyntaxKind::TermItem
                | SyntaxKind::Parbreak
                | SyntaxKind::LineComment
        );
        let rule = code
            && matches!(
                nodes.last().map(|n| n.kind()),
                Some(
                    SyntaxKind::SetRule
                        | SyntaxKind::ShowRule
                        | SyntaxKind::LetBinding
                        | SyntaxKind::ModuleImport
                        | SyntaxKind::ModuleInclude
                )
            );
        // Code that is only partly selected is formatted inside its content.
        let partly = code
            && overlaps(&whole, range)
            && !(range.start <= whole.start && whole.end <= range.end);
        if block || rule || partly {
            flush(&mut current, out);
            if (block || partly) && overlaps(&whole, range) {
                let mut found = Vec::new();
                for node in &nodes {
                    inner_markup(node, &mut found);
                }
                for body in found {
                    segments(&body, range, out);
                }
            }
        } else {
            current.extend(nodes);
        }
    }
    flush(&mut current, out);
}

/// Splits text pieces at the ends of the selection and marks what is inside.
fn mark(pieces: &mut Vec<Piece>, range: &Range<usize>) {
    for edge in [range.start, range.end] {
        let split = pieces
            .iter()
            .position(|p| p.kind == SyntaxKind::Text && p.old.start < edge && edge < p.old.end);
        if let Some(index) = split {
            let at = edge - pieces[index].old.start;
            let tail = pieces[index].text.split_off(at);
            let end = pieces[index].old.end;
            pieces[index].old.end = edge;
            let layers = pieces[index].layers.clone();
            pieces.insert(
                index + 1,
                Piece {
                    text: tail,
                    old: edge..end,
                    layers,
                    kind: SyntaxKind::Text,
                    selected: false,
                },
            );
        }
    }
    for piece in pieces.iter_mut() {
        piece.selected = overlaps(&piece.old, range);
    }
    // Formatting does not start or end on a space.
    let blank = |p: &Piece| matches!(p.kind, SyntaxKind::Space | SyntaxKind::Linebreak);
    for index in 0..pieces.len() {
        if pieces[index].selected && blank(&pieces[index]) {
            let before = index > 0 && pieces[index - 1].selected;
            pieces[index].selected = before;
        }
    }
    for index in (0..pieces.len()).rev() {
        if pieces[index].selected && blank(&pieces[index]) {
            let after = pieces.get(index + 1).is_some_and(|p| p.selected);
            pieces[index].selected = after;
        }
    }
}

/// The wrappers to write around each piece. A space is only wrapped when the
/// text on both sides of it is.
fn wrapped(pieces: &[Piece]) -> Vec<Vec<Layer>> {
    let mut layers: Vec<Vec<Layer>> = pieces.iter().map(|p| p.layers.clone()).collect();
    let blank = |p: &Piece| matches!(p.kind, SyntaxKind::Space | SyntaxKind::Linebreak);
    for (index, piece) in pieces.iter().enumerate() {
        if !blank(piece) {
            continue;
        }
        let before = pieces[..index].iter().rposition(|p| !blank(p));
        let after = pieces[index..]
            .iter()
            .position(|p| !blank(p))
            .map(|i| index + i);
        let shared = |layer: &Layer| {
            [before, after]
                .iter()
                .all(|side| side.is_some_and(|i| pieces[i].layers.contains(layer)))
        };
        layers[index].retain(shared);
    }
    layers
}

struct Writer {
    out: String,
    /// Extent of the selected pieces in `out`.
    selection: Option<Range<usize>>,
    /// Whether `out` ends with code that following text could extend.
    call: bool,
}

impl Writer {
    fn last(&self) -> Option<char> {
        self.out.chars().next_back()
    }

    fn push(&mut self, text: &str) {
        // Stop text from being read as more of the code before it.
        if self.call && matches!(self.last(), Some(']' | ')')) && text.starts_with(['(', '[', '.'])
        {
            self.out.push(';');
        }
        self.call = text.starts_with('#');
        self.out.push_str(text);
    }

    fn pieces(&mut self, pieces: &[Piece], layers: &[Vec<Layer>], after: Option<char>) {
        let mut index = 0;
        while index < pieces.len() {
            // The wrapper that covers the longest run goes outermost.
            let mut best: Option<(usize, Layer)> = None;
            for layer in &layers[index] {
                let length = layers[index..]
                    .iter()
                    .take_while(|l| l.contains(layer))
                    .count();
                if best.as_ref().is_none_or(|b| length > b.0) {
                    best = Some((length, layer.clone()));
                }
            }
            let Some((length, layer)) = best else {
                self.piece(&pieces[index], after, pieces.get(index + 1));
                index += 1;
                continue;
            };
            let end = index + length;
            let inner: Vec<Vec<Layer>> = layers[index..end]
                .iter()
                .map(|l| {
                    let mut rest = l.clone();
                    if let Some(at) = rest.iter().position(|x| *x == layer) {
                        rest.remove(at);
                    }
                    rest
                })
                .collect();
            let group = &pieces[index..end];
            let next = match pieces.get(end) {
                Some(_) if !layers[end].is_empty() => Some('#'),
                Some(piece) => piece.text.chars().next(),
                None => after,
            };
            let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            let spaced = |p: Option<&Piece>| p.is_some_and(|p| p.text.trim().is_empty());
            let mark = match layer.name.as_str() {
                "strong" => Some('*'),
                "emph" => Some('_'),
                _ => None,
            }
            .filter(|_| {
                !word(self.last()) && !word(next) && !spaced(group.first()) && !spaced(group.last())
            });
            match mark {
                Some(mark) => {
                    self.out.push(mark);
                    self.call = false;
                    self.pieces(group, &inner, Some(mark));
                    self.out.push(mark);
                    self.call = false;
                }
                None => {
                    self.push(&layer.opening());
                    self.pieces(group, &inner, Some(']'));
                    // A final `\` would swallow the bracket.
                    if self.out.ends_with('\\') && !self.out.ends_with("\\\\") {
                        self.out.push(' ');
                    }
                    self.out.push(']');
                    self.call = true;
                }
            }
            index = end;
        }
    }

    fn piece(&mut self, piece: &Piece, after: Option<char>, next: Option<&Piece>) {
        let start = self.out.len();
        self.push(&piece.text);
        if piece.selected {
            let from = self.out.len() - piece.text.len();
            let range = self.selection.get_or_insert(from..from);
            range.start = range.start.min(from.max(start));
            range.end = range.end.max(self.out.len());
        }
        // Keep a following word out of a code expression's name.
        let follows = next.map_or(after, |p| p.text.chars().next());
        let name = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
        if piece.text.starts_with('#')
            && piece.text.chars().next_back().is_some_and(name)
            && follows.is_some_and(|c| name(c) || matches!(c, '(' | '[' | '.'))
        {
            self.out.push(';');
        }
    }
}

fn change_case(pieces: &mut [Piece], to: Case) {
    let mut in_word = false;
    for piece in pieces {
        if piece.kind != SyntaxKind::Text || !piece.selected {
            in_word = piece
                .text
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
                && !matches!(piece.kind, SyntaxKind::Space);
            continue;
        }
        piece.text = piece
            .text
            .chars()
            .map(|c| {
                let upper = to == Case::Upper || (to == Case::Title && !in_word);
                in_word = c.is_alphanumeric() || c == '\'';
                if upper {
                    c.to_uppercase().to_string()
                } else {
                    c.to_lowercase().to_string()
                }
            })
            .collect();
    }
}

fn read(source: &Source, range: &Range<usize>) -> Vec<Segment> {
    let mut found = Vec::new();
    if let Some(markup) = container(&LinkedNode::new(source.root()), range) {
        segments(&markup, range, &mut found);
    }
    for segment in &mut found {
        mark(&mut segment.pieces, range);
    }
    found.retain(|s| s.pieces.iter().any(|p| p.selected));
    found
}

fn visible(piece: &&Piece) -> bool {
    piece.selected && !matches!(piece.kind, SyntaxKind::Space | SyntaxKind::Linebreak)
}

/// Properties that all of the selection has in common.
pub fn styles_of(text: &str, from: usize, to: usize) -> Styles {
    let segments = read(&Source::detached(text), &(from..to));
    let mut pieces = segments.iter().flat_map(|s| &s.pieces).filter(visible);
    let Some(first) = pieces.next() else {
        return Styles::new();
    };
    let mut common = first.styles();
    for piece in pieces {
        let styles = piece.styles();
        common.retain(|key, value| styles.get(key) == Some(value));
    }
    common
}

/// The changes that format a selection, and where the selection ends up.
pub(crate) struct Formatted {
    pub changes: Vec<(Range<usize>, String)>,
    pub selection: Range<usize>,
}

pub(crate) fn format(source: &Source, range: Range<usize>, op: &FormatOp) -> Option<Formatted> {
    let mut segments = read(source, &range);
    let on = match op {
        FormatOp::Toggle { style } => !segments
            .iter()
            .flat_map(|s| &s.pieces)
            .filter(visible)
            .all(|p| p.layers.iter().any(|l| l.has(style))),
        _ => true,
    };
    let (style, value) = match op {
        FormatOp::Toggle { style } => (Some(style.as_str()), on.then_some("")),
        FormatOp::Set { style, value } => (Some(style.as_str()), value.as_deref()),
        _ => (None, None),
    };
    let added = match (style, value) {
        (Some(style), Some(value)) => Some(layer(style, value)?),
        _ => None,
    };
    let text = source.text();
    let mut changes = Vec::new();
    let mut selection: Option<Range<usize>> = None;
    let mut shift = 0isize;
    for segment in &mut segments {
        for piece in segment.pieces.iter_mut().filter(|p| p.selected) {
            if matches!(op, FormatOp::Clear) {
                piece.layers.clear();
            }
            if let Some(style) = style {
                remove(&mut piece.layers, style);
                // Raised and lowered text exclude each other.
                match style {
                    "super" => remove(&mut piece.layers, "sub"),
                    "sub" => remove(&mut piece.layers, "super"),
                    _ => {}
                }
                piece.layers.extend(added.clone());
            }
        }
        if let FormatOp::Case { to } = op {
            change_case(&mut segment.pieces, *to);
        }
        let mut writer = Writer {
            out: String::new(),
            selection: None,
            call: false,
        };
        // The writer sees the text before it, to choose between `*` and `#strong`.
        let before = text[..segment.range.start].chars().next_back();
        writer.out.extend(before);
        let skip = writer.out.len();
        let layers = wrapped(&segment.pieces);
        let after = text[segment.range.end..].chars().next();
        writer.pieces(&segment.pieces, &layers, after);
        if let Some(found) = writer.selection {
            let base = segment.range.start.checked_add_signed(shift)?;
            let found = base + found.start - skip..base + found.end - skip;
            let whole = selection.get_or_insert(found.clone());
            whole.end = found.end;
        }
        let written = writer.out.split_off(skip);
        shift += written.len() as isize - segment.range.len() as isize;
        changes.push((segment.range.clone(), written));
    }
    Some(Formatted {
        changes,
        selection: selection?,
    })
}
