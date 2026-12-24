//! Formatted content as it moves through the clipboard: a list of blocks, each
//! holding runs of text. Code is never part of a fragment.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast::{self, AstNode};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::data;
use crate::document::{escape, is_prose};
use crate::format::{Layer, Styles, layer};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockKind {
    #[default]
    Paragraph,
    Heading,
    Bullet,
    Number,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub kind: BlockKind,
    /// Heading level, from 1.
    #[serde(default)]
    pub level: usize,
    pub runs: Vec<Run>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// A `\n` is a line break inside the block.
    pub text: String,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub link: Option<String>,
    /// Other properties, such as `strike` or `size`.
    #[serde(default)]
    pub styles: Styles,
}

impl Run {
    fn same_style(&self, other: &Run) -> bool {
        self.bold == other.bold
            && self.italic == other.italic
            && self.underline == other.underline
            && self.link == other.link
            && self.styles == other.styles
    }
}

/// The content between two byte offsets of the source.
pub fn fragment(text: &str, from: usize, to: usize) -> Vec<Block> {
    let source = Source::detached(text);
    let mut reader = Reader {
        range: from..to,
        blocks: Vec::new(),
        open: false,
        next: Block::default(),
    };
    reader.walk(&LinkedNode::new(source.root()), &Run::default());
    reader.blocks.retain_mut(|block| {
        if let Some(first) = block.runs.first_mut() {
            first.text = first.text.trim_start_matches(' ').to_owned();
        }
        if let Some(last) = block.runs.last_mut() {
            last.text = last.text.trim_end_matches(' ').to_owned();
        }
        block.runs.retain(|run| !run.text.is_empty());
        !block.runs.is_empty()
    });
    reader.blocks
}

struct Reader {
    range: Range<usize>,
    blocks: Vec<Block>,
    /// Whether the last block still takes text.
    open: bool,
    /// Kind of the block that the next text starts.
    next: Block,
}

impl Reader {
    fn push(&mut self, text: &str, style: &Run) {
        if text.is_empty() {
            return;
        }
        if !self.open {
            self.blocks.push(self.next.clone());
            self.open = true;
        }
        let runs = &mut self.blocks.last_mut().expect("a block is open").runs;
        match runs.last_mut() {
            Some(last) if last.same_style(style) => last.text.push_str(text),
            _ => runs.push(Run {
                text: text.to_owned(),
                ..style.clone()
            }),
        }
    }

    fn walk(&mut self, node: &LinkedNode, style: &Run) {
        let range = node.range();
        if range.end <= self.range.start || range.start >= self.range.end {
            return;
        }
        let mut style = style.clone();
        match node.kind() {
            SyntaxKind::Strong => style.bold = true,
            SyntaxKind::Emph => style.italic = true,
            SyntaxKind::Heading | SyntaxKind::ListItem | SyntaxKind::EnumItem => {
                let (kind, level) = match node.get().cast::<ast::Heading>() {
                    Some(heading) => (BlockKind::Heading, heading.depth().get()),
                    None if node.kind() == SyntaxKind::ListItem => (BlockKind::Bullet, 0),
                    None => (BlockKind::Number, 0),
                };
                self.open = false;
                self.next = Block {
                    kind,
                    level,
                    runs: Vec::new(),
                };
                for child in node.children() {
                    self.walk(&child, &style);
                }
                self.open = false;
                self.next = Block::default();
                return;
            }
            SyntaxKind::LetBinding | SyntaxKind::SetRule | SyntaxKind::ShowRule => return,
            SyntaxKind::FuncCall => {
                // A data field is copied as the braces that make it again.
                if let Some(path) = data::parse(&format!("#{}", node.get().full_text())) {
                    self.push(&format!("{{{{{path}}}}}"), &style);
                    return;
                }
                if let Some(call) = node.get().cast::<ast::FuncCall>() {
                    match call.callee().to_untyped().full_text().as_str() {
                        "strong" => style.bold = true,
                        "emph" => style.italic = true,
                        "underline" => style.underline = true,
                        "link" => {
                            style.link = call.args().items().find_map(|arg| match arg {
                                ast::Arg::Pos(ast::Expr::Str(url)) => Some(url.get().to_string()),
                                _ => None,
                            });
                        }
                        _ => {
                            if let Some(layer) = Layer::from_call(call) {
                                style.styles.extend(layer.styles());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if node.children().len() > 0 {
            for child in node.children() {
                self.walk(&child, &style);
            }
            return;
        }
        if !is_prose(node) {
            return;
        }
        let from = self.range.start.max(range.start) - range.start;
        let to = self.range.end.min(range.end) - range.start;
        let leaf = node.leaf_text();
        match node.kind() {
            SyntaxKind::Parbreak => {
                self.open = false;
                self.next = Block::default();
            }
            SyntaxKind::Text => self.push(leaf.get(from..to).unwrap_or_default(), &style),
            SyntaxKind::Space => self.push(" ", &style),
            SyntaxKind::Linebreak => self.push("\n", &style),
            SyntaxKind::Escape => {
                let shown = node
                    .get()
                    .cast::<ast::Escape>()
                    .map(|e| e.get().to_string());
                self.push(&shown.unwrap_or_default(), &style);
            }
            SyntaxKind::Shorthand => {
                let shown = node
                    .get()
                    .cast::<ast::Shorthand>()
                    .map(|s| s.get().to_string());
                self.push(&shown.unwrap_or_default(), &style);
            }
            SyntaxKind::Link => {
                let mut linked = style.clone();
                linked.link = Some(leaf.to_string());
                self.push(leaf, &linked);
            }
            _ => self.push(leaf, &style),
        }
    }
}

/// Typst source for a fragment placed between `before` and `after`.
pub(crate) fn to_source(blocks: &[Block], before: &str, after: &str, eol: &str) -> String {
    let mut out = String::new();
    for (index, block) in blocks.iter().enumerate() {
        let list = |b: &Block| matches!(b.kind, BlockKind::Bullet | BlockKind::Number);
        let so_far = format!("{before}{out}");
        let line = so_far.rsplit('\n').next().unwrap_or("");
        let marker = match block.kind {
            BlockKind::Paragraph => String::new(),
            BlockKind::Heading => format!("{} ", "=".repeat(block.level.clamp(1, 6))),
            BlockKind::Bullet => "- ".into(),
            BlockKind::Number => "+ ".into(),
        };
        if index > 0 {
            let adjacent = list(block) && list(&blocks[index - 1]);
            out.push_str(&eol.repeat(if adjacent { 1 } else { 2 }));
        } else if !marker.is_empty() && !line.trim().is_empty() {
            // A single pasted heading or item joins the text around it.
            if blocks.len() > 1 {
                out.push_str(&eol.repeat(2));
            }
        }
        let at_line_start = format!("{before}{out}")
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .trim()
            .is_empty();
        if at_line_start {
            out.push_str(&marker);
        }
        for (position, run) in block.runs.iter().enumerate() {
            let last = index + 1 == blocks.len() && position + 1 == block.runs.len();
            let next = match block.runs.get(position + 1) {
                Some(run) => run.text.chars().next(),
                None if last => after.chars().next(),
                None => None,
            };
            let written = format!("{before}{out}");
            out.push_str(&run_source(run, &written, next, eol));
        }
    }
    // Text after a pasted heading or item must not become part of it.
    let block_end = blocks.len() > 1
        && blocks
            .last()
            .is_some_and(|b| b.kind != BlockKind::Paragraph);
    if block_end && !after.is_empty() && !after.starts_with(['\r', '\n']) {
        out.push_str(&eol.repeat(2));
    }
    out
}

fn run_source(run: &Run, before: &str, next: Option<char>, eol: &str) -> String {
    let core = run.text.trim_matches([' ', '\n']);
    let lead = &run.text[..run.text.len() - run.text.trim_start_matches([' ', '\n']).len()];
    if core.is_empty() {
        return run.text.replace('\n', &format!(" \\{eol}"));
    }
    let trail = &run.text[lead.len() + core.len()..];
    let lines = |text: &str| text.replace('\n', &format!(" \\{eol}"));
    let mut out = lines(lead);
    let styled =
        run.bold || run.italic || run.underline || run.link.is_some() || !run.styles.is_empty();
    let start = format!("{before}{out}");
    let follows = trail.chars().next().or(next);
    let mut body = core
        .split('\n')
        .enumerate()
        .map(|(i, line)| {
            // Text right after a marker is still at the start of its line.
            let marker_only = start
                .rsplit('\n')
                .next()
                .is_some_and(|l| l.trim().chars().all(|c| "=-+".contains(c)));
            let context = if i == 0 && !styled && marker_only {
                ""
            } else if i == 0 && !styled {
                start.as_str()
            } else if i == 0 {
                "x"
            } else {
                ""
            };
            escape(context, line, "")
        })
        .collect::<Vec<_>>()
        .join(&format!(" \\{eol}"));
    // `*` and `_` only work at word edges; the function forms work anywhere.
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let shorthand = !word(start.chars().next_back()) && !word(follows);
    let mut call = false;
    for (on, mark, name) in [(run.italic, "_", "emph"), (run.bold, "*", "strong")] {
        if !on {
            continue;
        }
        (body, call) = if shorthand {
            (format!("{mark}{body}{mark}"), false)
        } else {
            (format!("#{name}[{body}]"), true)
        };
    }
    for (style, value) in &run.styles {
        if let Some(wrapper) = layer(style, value) {
            (body, call) = (wrapper.around(&body), true);
        }
    }
    if run.underline {
        (body, call) = (format!("#underline[{body}]"), true);
    }
    if let Some(url) = &run.link {
        let url = url.replace('\\', "\\\\").replace('"', "\\\"");
        (body, call) = (format!("#link(\"{url}\")[{body}]"), true);
    }
    out.push_str(&body);
    // Stop the following text from being read as part of the call.
    if call && matches!(follows, Some('(' | '[' | '.')) {
        out.push(';');
    }
    out.push_str(&lines(trail));
    out
}
