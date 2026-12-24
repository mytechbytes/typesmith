//! Tables of contents, footnotes, endnotes, captions, bookmarks, numbering and
//! cross-references. Contents, footnotes and labels are Typst's own. Typst has no endnotes, so the document is given two small
//! functions: one marks a note, the other lists them.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind, parse};

use crate::document::{Document, EditError};
use crate::picture::{self, Picture};
use crate::table;

const BEGIN: &str = "// notes:begin";
const END: &str = "// notes:end";

const DEFINITIONS: [&str; 14] = [
    BEGIN,
    "#let dc-notes = state(\"dc-notes\", ())",
    "#let dc-endnote(body) = context {",
    "  let number = dc-notes.get().len() + 1",
    "  dc-notes.update(notes => notes + (body,))",
    "  super(str(number))",
    "}",
    "#let dc-endnotes() = context {",
    "  let notes = dc-notes.final()",
    "  if notes.len() > 0 {",
    "    enum(..notes)",
    "  }",
    "}",
    END,
];

const LIST: [&str; 3] = ["#heading(numbering: none)[Notes]", "", "#dc-endnotes()"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentsKind {
    Headings,
    Figures,
    Tables,
}

impl ContentsKind {
    fn target(self) -> Option<&'static str> {
        match self {
            ContentsKind::Headings => None,
            ContentsKind::Figures => Some("figure.where(kind: image)"),
            ContentsKind::Tables => Some("figure.where(kind: table)"),
        }
    }
}

/// A list made by Typst's `outline`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Contents {
    pub from: usize,
    pub to: usize,
    pub kind: ContentsKind,
    /// As markup. Without one Typst supplies a heading in the document's language.
    pub title: Option<String>,
    /// Heading levels listed; all without it.
    pub depth: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    Foot,
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub from: usize,
    pub to: usize,
    pub kind: NoteKind,
    /// As markup.
    pub text: String,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct References {
    pub contents: Vec<Contents>,
    pub notes: Vec<Note>,
    /// What a cross-reference can point to.
    pub targets: Vec<Target>,
    pub links: Vec<Link>,
    pub numbering: Numbering,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetKind {
    Heading,
    Figure,
    Table,
    Bookmark,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Target {
    pub from: usize,
    pub to: usize,
    pub kind: TargetKind,
    /// The label; one is made when it is first pointed to.
    pub name: Option<String>,
    /// The heading, caption or bookmark name, as written.
    pub title: String,
}

/// What a cross-reference prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Show {
    Number,
    Page,
    Title,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub name: String,
    pub show: Show,
    /// Nothing has the label.
    pub broken: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Numbering {
    pub headings: bool,
    /// Figures and tables are numbered by chapter, as in 2.1.
    pub chapters: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ReferenceOp {
    /// Puts a list on its own lines before the paragraph at `at`.
    InsertContents {
        at: usize,
        kind: ContentsKind,
    },
    /// Changes the list that starts at `at`.
    ChangeContents {
        at: usize,
        title: Option<String>,
        depth: Option<u32>,
    },
    InsertNote {
        at: usize,
        kind: NoteKind,
        text: String,
    },
    ChangeNote {
        at: usize,
        text: String,
    },
    /// Removes the contents, note or cross-reference that starts at `at`.
    Remove {
        at: usize,
    },
    /// Sets or, without text, removes the caption of the table holding `at`.
    Caption {
        at: usize,
        text: Option<String>,
    },
    Bookmark {
        at: usize,
        name: String,
    },
    /// Renames a label and every reference to it.
    Rename {
        name: String,
        to: String,
    },
    /// Removes a bookmark and every reference to it.
    RemoveBookmark {
        name: String,
    },
    /// Refers at `at` to the target that starts at `target`.
    Link {
        at: usize,
        target: usize,
        show: Show,
    },
    Numbering {
        headings: bool,
        chapters: bool,
    },
}

fn write_contents(kind: ContentsKind, title: Option<&str>, depth: Option<u32>) -> String {
    let mut args = Vec::new();
    if let Some(title) = title {
        args.push(format!("title: [{title}]"));
    }
    if let Some(target) = kind.target() {
        args.push(format!("target: {target}"));
    }
    if let Some(depth) = depth {
        args.push(format!("depth: {depth}"));
    }
    format!("#outline({})", args.join(", "))
}

fn write_note(kind: NoteKind, text: &str) -> String {
    match kind {
        NoteKind::Foot => format!("#footnote[{text}]"),
        NoteKind::End => format!("#dc-endnote[{text}]"),
    }
}

/// Markup that can sit between square brackets.
fn markup(text: &str) -> bool {
    let wrapped = format!("#[{text}]");
    let root = parse(&wrapped);
    root.errors_and_warnings().0.is_empty()
        && root
            .children()
            .nth(1)
            .is_some_and(|n| n.len() == wrapped.len() - 1)
}

/// The lines from a marker that begins them to one that ends them.
pub(crate) fn block_range(text: &str) -> Option<Range<usize>> {
    let start = text.find(BEGIN)?;
    let end = start + text[start..].find(END)? + END.len();
    Some(start..end)
}

type Listed = (ContentsKind, Option<String>, Option<u32>);

/// The settings of an `outline` call, if they are only ones written here.
fn contents_of(call: &LinkedNode, text: &str) -> Option<Listed> {
    let args = call.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let mut kind = ContentsKind::Headings;
    let (mut title, mut depth) = (None, None);
    for arg in args.children().filter(|c| c.kind() == SyntaxKind::Named) {
        let name = arg.get().cast::<ast::Named>()?.name();
        let value = &text[arg.children().next_back()?.range()];
        match name.as_str() {
            "title" => title = Some(value.strip_prefix('[')?.strip_suffix(']')?.to_owned()),
            "depth" => depth = Some(value.parse().ok()?),
            "target" => {
                kind = [ContentsKind::Figures, ContentsKind::Tables]
                    .into_iter()
                    .find(|k| k.target() == Some(value))?;
            }
            _ => return None,
        }
    }
    Some((kind, title, depth))
}

/// The contents lists and notes of a document, in order. Only those written as
/// this module writes them; anything else is left to Source view.
pub fn references(text: &str) -> References {
    fn walk(node: &LinkedNode, text: &str, out: &mut References) {
        if node.kind() == SyntaxKind::FuncCall
            && node
                .prev_sibling()
                .is_some_and(|p| p.kind() == SyntaxKind::Hash)
            && let Some(call) = node.get().cast::<ast::FuncCall>()
            && let ast::Expr::Ident(name) = call.callee()
        {
            let range = node.offset() - 1..node.range().end;
            let source = &text[range.clone()];
            if name.as_str() == "outline" {
                if let Some((kind, title, depth)) = contents_of(node, text)
                    && write_contents(kind, title.as_deref(), depth) == source
                {
                    out.contents.push(Contents {
                        from: range.start,
                        to: range.end,
                        kind,
                        title,
                        depth,
                    });
                }
            } else if let Some(kind) = match name.as_str() {
                "footnote" => Some(NoteKind::Foot),
                "dc-endnote" => Some(NoteKind::End),
                _ => None,
            } {
                let open = write_note(kind, "").len() - 1;
                if let Some(body) = source.get(open..source.len() - 1)
                    && write_note(kind, body) == source
                {
                    out.notes.push(Note {
                        from: range.start,
                        to: range.end,
                        kind,
                        text: body.to_owned(),
                    });
                }
            }
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let mut out = References {
        numbering: numbering_of(text),
        ..References::default()
    };
    walk(&root, text, &mut out);
    gather(&root, text, &mut out);
    let labels = labels(&root, text);
    // Without a bibliography an unknown `@key` can only be a mistake.
    let cited = text.contains("#bibliography(");
    for link in &mut out.links {
        link.broken = !labels.iter().any(|(name, _)| *name == link.name)
            && !(cited && text[link.from..].starts_with('@'));
    }
    out
}

const NUMBERING: [&str; 2] = ["// numbering:begin", "// numbering:end"];
const HEADINGS: &str = "#set heading(numbering: \"1.1\")";
const CHAPTERS: [&str; 2] = [
    "#set figure(numbering: n => numbering(\"1.1\", counter(heading).get().first(), n))",
    "#show heading.where(level: 1): it => counter(figure.where(kind: image)).update(0) + counter(figure.where(kind: table)).update(0) + it",
];
/// A figure is otherwise kept on one page, which a long table cannot be.
const BREAKABLE: &str = "#show figure.where(kind: table): set block(breakable: true)";

pub(crate) fn numbering_range(text: &str) -> Option<Range<usize>> {
    let start = text.find(NUMBERING[0])?;
    let end = start + text[start..].find(NUMBERING[1])? + NUMBERING[1].len();
    Some(start..end)
}

fn numbering_of(text: &str) -> Numbering {
    let block = numbering_range(text).map_or("", |r| &text[r]);
    Numbering {
        headings: block.contains(HEADINGS),
        chapters: block.contains(CHAPTERS[0]),
    }
}

/// Every label and where it is written.
fn labels(node: &LinkedNode, text: &str) -> Vec<(String, Range<usize>)> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<(String, Range<usize>)>) {
        // A label inside a call names something; it does not define it.
        if node.kind() == SyntaxKind::Label
            && !node.parent().is_some_and(|p| p.kind() == SyntaxKind::Args)
        {
            let range = node.range();
            out.push((text[range.start + 1..range.end - 1].to_owned(), range));
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    walk(node, text, &mut out);
    out
}

/// The label written after a node, on the same line.
fn label_after(node: &LinkedNode, text: &str) -> Option<(String, Range<usize>)> {
    let line = &text[node.range().end..];
    let rest = line.trim_start_matches([' ', '\t']);
    let start = node.range().end + line.len() - rest.len();
    let name = rest.strip_prefix('<')?.split_once('>')?.0;
    valid_name(name).then(|| (name.to_owned(), start..start + name.len() + 2))
}

fn call_name<'a>(node: &'a LinkedNode) -> Option<&'a str> {
    match node.get().cast::<ast::FuncCall>()?.callee() {
        ast::Expr::Ident(name) => Some(name.get()),
        _ => None,
    }
}

fn holds_table(node: &LinkedNode) -> bool {
    node.kind() == SyntaxKind::FuncCall && call_name(node) == Some("table")
        || node.children().any(|c| holds_table(&c))
}

fn caption_of(figure: &LinkedNode, text: &str) -> Option<String> {
    let args = figure.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let named = args.children().find(|c| {
        c.get()
            .cast::<ast::Named>()
            .is_some_and(|n| n.name().as_str() == "caption")
    })?;
    let value = &text[named.children().next_back()?.range()];
    Some(value.strip_prefix('[')?.strip_suffix(']')?.to_owned())
}

fn link_code(name: &str, show: Show, kind: TargetKind) -> String {
    match show {
        Show::Number => format!("#ref(<{name}>)"),
        Show::Page => {
            format!("#context link(<{name}>)[page #counter(page).at(<{name}>).first()]")
        }
        Show::Title => {
            let body = match kind {
                TargetKind::Heading => "body",
                _ => "caption.body",
            };
            format!("#context link(<{name}>)[#query(<{name}>).first().{body}]")
        }
    }
}

/// Targets and cross-references.
fn gather(node: &LinkedNode, text: &str, out: &mut References) {
    let range = node.range();
    match node.kind() {
        SyntaxKind::Heading => {
            let line = &text[range.clone()];
            // The label may be read as part of the heading or follow it.
            let inside = line.trim_end().strip_suffix('>').and_then(|rest| {
                let (before, name) = rest.rsplit_once('<')?;
                valid_name(name).then(|| (before.len(), name.to_owned()))
            });
            let (end, name) = match inside {
                Some((end, name)) => (range.start + end, Some(name)),
                None => (range.end, label_after(node, text).map(|l| l.0)),
            };
            let written = text[range.start..end].trim_end();
            out.targets.push(Target {
                from: range.start,
                to: range.start + written.len(),
                kind: TargetKind::Heading,
                name,
                title: written.trim_start_matches('=').trim().to_owned(),
            });
        }
        SyntaxKind::RefMarker => out.links.push(Link {
            from: range.start,
            to: range.end,
            name: text[range.start + 1..range.end].to_owned(),
            show: Show::Number,
            broken: false,
        }),
        SyntaxKind::FuncCall if call_name(node) == Some("figure") => {
            if let Some(title) = caption_of(node, text) {
                let kind = if holds_table(node) {
                    TargetKind::Table
                } else {
                    TargetKind::Figure
                };
                out.targets.push(Target {
                    from: range.start,
                    to: range.end,
                    kind,
                    name: label_after(node, text).map(|l| l.0),
                    title,
                });
            }
        }
        _ => {}
    }
    // Expressions this module writes, recognised by writing them again.
    if node
        .prev_sibling()
        .is_some_and(|p| p.kind() == SyntaxKind::Hash)
        && text[..range.start].ends_with('#')
    {
        let whole = range.start - 1..range.end;
        let source = &text[whole.clone()];
        if let Some((name, _)) = source.split_once('<').and_then(|s| s.1.split_once('>')) {
            let shows = [
                (Show::Number, TargetKind::Heading),
                (Show::Page, TargetKind::Heading),
                (Show::Title, TargetKind::Heading),
                (Show::Title, TargetKind::Figure),
            ];
            if let Some((show, _)) = shows
                .into_iter()
                .find(|(show, kind)| link_code(name, *show, *kind) == source)
            {
                out.links.push(Link {
                    from: whole.start,
                    to: whole.end,
                    name: name.to_owned(),
                    show,
                    broken: false,
                });
                return;
            }
        }
        if source == "#metadata(\"bookmark\")"
            && let Some((name, label)) = label_after(node, text)
        {
            out.targets.push(Target {
                from: whole.start,
                to: label.end,
                kind: TargetKind::Bookmark,
                name: Some(name.clone()),
                title: name,
            });
        }
    }
    for child in node.children() {
        gather(&child, text, out);
    }
}

fn valid_name(name: &str) -> bool {
    let written = format!("<{name}>");
    let root = parse(&written);
    root.errors_and_warnings().0.is_empty()
        && root
            .children()
            .next()
            .is_some_and(|n| n.kind() == SyntaxKind::Label && n.len() == written.len())
}

/// The captioned figure written around a table.
pub(crate) struct Around {
    /// The whole of it, its label included.
    pub range: Range<usize>,
    pub name: Option<String>,
}

pub(crate) fn figure_around(text: &str, table: &Range<usize>) -> Option<Around> {
    fn walk(node: &LinkedNode, text: &str, table: &Range<usize>) -> Option<Around> {
        if node.kind() == SyntaxKind::FuncCall
            && call_name(node) == Some("figure")
            && text[..node.offset()].ends_with('#')
            && let Some(caption) = caption_of(node, text)
        {
            let start = node.offset() - 1;
            let end = node.range().end;
            let head = format!("#figure(caption: [{caption}])[");
            if text[start..end].starts_with(&head)
                && text.get(start + head.len()..end - 1)?.trim() == &text[table.clone()]
            {
                let label = label_after(node, text);
                return Some(Around {
                    range: start..label.as_ref().map_or(end, |l| l.1.end),
                    name: label.map(|l| l.0),
                });
            }
        }
        node.children().find_map(|c| walk(&c, text, table))
    }
    let source = Source::detached(text);
    walk(&LinkedNode::new(source.root()), text, table)
}

impl Document {
    /// Returns where the caret now is.
    pub fn reference(&mut self, op: &ReferenceOp, cursor: usize) -> Result<usize, EditError> {
        match op {
            ReferenceOp::InsertContents { at, kind } => {
                let code = write_contents(*kind, None, None);
                self.insert_block(*at, &code)
            }
            ReferenceOp::ChangeContents { at, title, depth } => {
                let found = references(self.text())
                    .contents
                    .into_iter()
                    .find(|c| c.from == *at)
                    .ok_or(EditError::Protected)?;
                let title = title.as_deref().filter(|t| !t.is_empty());
                if !title.is_none_or(markup) || depth.is_some_and(|d| !(1..=6).contains(&d)) {
                    return Err(EditError::Protected);
                }
                let written = write_contents(found.kind, title, *depth);
                self.rewrite_at(found.from..found.to, written, cursor)
            }
            ReferenceOp::InsertNote { at, kind, text } => self.insert_note(*at, *kind, text),
            ReferenceOp::ChangeNote { at, text } => {
                let found = self.note(*at)?;
                if !markup(text) {
                    return Err(EditError::Protected);
                }
                let written = write_note(found.kind, text);
                self.rewrite_at(found.from..found.to, written, cursor)
            }
            ReferenceOp::Remove { at } => self.remove_reference(*at, cursor),
            ReferenceOp::Caption { at, text } => self.caption(*at, text.as_deref(), cursor),
            ReferenceOp::Bookmark { at, name } => self.add_bookmark(*at, name),
            ReferenceOp::Rename { name, to } => self.rename_label(name, to, cursor),
            ReferenceOp::RemoveBookmark { name } => self.remove_bookmark(name, cursor),
            ReferenceOp::Link { at, target, show } => self.add_link(*at, *target, *show),
            ReferenceOp::Numbering { headings, chapters } => {
                let numbering = Numbering {
                    headings: *headings || *chapters,
                    chapters: *chapters,
                };
                let pointed = references(self.text())
                    .links
                    .iter()
                    .any(|l| l.show == Show::Number && self.is_heading(&l.name));
                if pointed && !numbering.headings {
                    return Err(EditError::Protected);
                }
                self.set_up(numbering, cursor)
            }
        }
    }

    fn note(&self, at: usize) -> Result<Note, EditError> {
        references(self.text())
            .notes
            .into_iter()
            .find(|n| n.from == at)
            .ok_or(EditError::Protected)
    }

    fn rewrite_at(
        &mut self,
        range: Range<usize>,
        with: String,
        cursor: usize,
    ) -> Result<usize, EditError> {
        let after = if cursor >= range.end {
            cursor - range.len() + with.len()
        } else {
            cursor.min(range.start)
        };
        if self.text()[range.clone()] != with {
            self.splice(range, with, cursor, after)?;
        }
        Ok(after)
    }

    fn is_heading(&self, name: &str) -> bool {
        references(self.text())
            .targets
            .iter()
            .any(|t| t.kind == TargetKind::Heading && t.name.as_deref() == Some(name))
    }

    /// Writes the lines numbering needs, or removes them when it needs none.
    fn set_up(&mut self, numbering: Numbering, cursor: usize) -> Result<usize, EditError> {
        let eol = self.line_ending();
        let tables = references(self.text())
            .targets
            .iter()
            .any(|t| t.kind == TargetKind::Table);
        let mut lines = vec![NUMBERING[0]];
        if numbering.headings {
            lines.push(HEADINGS);
        }
        if numbering.chapters {
            lines.extend(CHAPTERS);
        }
        if tables {
            lines.push(BREAKABLE);
        }
        let empty = lines.len() == 1;
        lines.push(NUMBERING[1]);
        let block = lines.join(eol);
        match numbering_range(self.text()) {
            Some(mut range) if empty => {
                for _ in 0..2 {
                    if self.text()[range.end..].starts_with(eol) {
                        range.end += eol.len();
                    }
                }
                self.rewrite_at(range, String::new(), cursor)
            }
            Some(range) => self.rewrite_at(range, block, cursor),
            None if empty => Ok(cursor),
            None => {
                let written = format!("{block}{eol}{eol}");
                let after = cursor + written.len();
                self.splice(0..0, written, cursor, after)?;
                Ok(after)
            }
        }
    }

    fn caption(
        &mut self,
        at: usize,
        caption: Option<&str>,
        cursor: usize,
    ) -> Result<usize, EditError> {
        let table = table::range_at(self.text(), at).ok_or(EditError::Protected)?;
        let caption = caption.filter(|c| !c.is_empty());
        if !caption.is_none_or(markup) {
            return Err(EditError::Protected);
        }
        let steps = self.undo_steps();
        let eol = self.line_ending();
        let found = figure_around(self.text(), &table);
        // In one change, so that the brackets are never left unmatched.
        let (range, written) = match (&found, caption) {
            (None, None) => return Ok(cursor),
            (None, Some(_)) => (table.clone(), self.text()[table.clone()].to_owned()),
            (Some(found), _) => (found.range.clone(), self.text()[table.clone()].to_owned()),
        };
        let mut written = written;
        let mut head = 0;
        if let Some(caption) = caption {
            let opening = format!("#figure(caption: [{caption}])[{eol}");
            head = opening.len();
            let label = found.as_ref().and_then(|f| f.name.as_deref());
            let label = label.map_or(String::new(), |name| format!(" <{name}>"));
            written = format!("{opening}{written}{eol}]{label}");
        }
        // The caret keeps its place in the table.
        let mut cursor = if (table.start..=table.end).contains(&cursor) {
            range.start + head + (cursor - table.start)
        } else if cursor >= range.end {
            cursor - range.len() + written.len()
        } else {
            cursor.min(range.start)
        };
        if self.text()[range.clone()] != written {
            self.splice(range, written, cursor, cursor)?;
        }
        cursor = self.set_up(numbering_of(self.text()), cursor)?;
        self.join_from(steps);
        Ok(cursor)
    }

    fn add_bookmark(&mut self, at: usize, name: &str) -> Result<usize, EditError> {
        if !valid_name(name) || self.has_label(name) || self.text().get(..at).is_none() {
            return Err(EditError::Protected);
        }
        self.check(at)?;
        let written = format!("#metadata(\"bookmark\") <{name}>");
        let end = at + written.len();
        self.splice(at..at, written, at, end)?;
        Ok(end)
    }

    /// Takes the `;` that ended an expression, if one did.
    fn with_semicolon(&self, range: Range<usize>) -> Range<usize> {
        let ends = self.text()[range.end..].starts_with(';');
        range.start..range.end + usize::from(ends)
    }

    fn has_label(&self, name: &str) -> bool {
        let source = Source::detached(self.text());
        labels(&LinkedNode::new(source.root()), self.text())
            .iter()
            .any(|(n, _)| n == name)
    }

    fn rename_label(&mut self, name: &str, to: &str, cursor: usize) -> Result<usize, EditError> {
        fn walk(node: &LinkedNode, text: &str, name: &str, out: &mut Vec<Range<usize>>) {
            let range = node.range();
            let inner = match node.kind() {
                SyntaxKind::Label => Some(range.start + 1..range.end - 1),
                SyntaxKind::RefMarker => Some(range.start + 1..range.end),
                _ => None,
            };
            out.extend(inner.filter(|r| &text[r.clone()] == name));
            for child in node.children() {
                walk(&child, text, name, out);
            }
        }
        let source = Source::detached(self.text());
        let mut found = Vec::new();
        walk(
            &LinkedNode::new(source.root()),
            self.text(),
            name,
            &mut found,
        );
        if found.is_empty() || self.has_label(to) || !valid_name(to) {
            return Err(EditError::Protected);
        }
        let steps = self.undo_steps();
        let mut cursor = cursor;
        for range in found.into_iter().rev() {
            cursor = self.rewrite_at(range, to.to_owned(), cursor)?;
        }
        self.join_from(steps);
        Ok(cursor)
    }

    fn remove_bookmark(&mut self, name: &str, cursor: usize) -> Result<usize, EditError> {
        let found = references(self.text());
        let bookmark = found
            .targets
            .iter()
            .find(|t| t.kind == TargetKind::Bookmark && t.name.as_deref() == Some(name))
            .ok_or(EditError::Protected)?;
        let mut ranges: Vec<Range<usize>> = found
            .links
            .iter()
            .filter(|l| l.name == name)
            .map(|l| l.from..l.to)
            .chain(std::iter::once(bookmark.from..bookmark.to))
            .collect();
        ranges.sort_by_key(|r| std::cmp::Reverse(r.start));
        let steps = self.undo_steps();
        let mut cursor = cursor;
        for range in ranges {
            let range = self.with_semicolon(range);
            cursor = self.rewrite_at(range, String::new(), cursor)?;
        }
        self.join_from(steps);
        Ok(cursor)
    }

    /// Gives a target a label if it has none. Returns it and where `at` now is.
    fn labelled(&mut self, target: &Target, at: usize) -> Result<(String, usize), EditError> {
        if let Some(name) = &target.name {
            return Ok((name.clone(), at));
        }
        let text = self.text();
        let stem = match target.kind {
            TargetKind::Heading => {
                let slug = target
                    .title
                    .to_lowercase()
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .filter(|w| !w.is_empty())
                    .take(3)
                    .collect::<Vec<_>>()
                    .join("-");
                format!("sec-{slug}").trim_end_matches('-').to_owned()
            }
            TargetKind::Table => "tab".to_owned(),
            _ => "fig".to_owned(),
        };
        let name = std::iter::once(stem.clone())
            .filter(|_| target.kind == TargetKind::Heading)
            .chain((1..).map(|n| format!("{stem}-{n}")))
            .find(|n| !self.has_label(n))
            .expect("numbers do not run out");
        // A picture keeps its label within itself, however it is wrapped.
        let picture: Option<(Range<usize>, Picture)> = (target.kind == TargetKind::Figure)
            .then(|| {
                let source = Source::detached(text);
                let root = LinkedNode::new(source.root());
                let leaf = root.leaf_at(target.from, typst_syntax::Side::After)?;
                picture::expression(&leaf, text)
            })
            .flatten();
        let hashed = text[..target.from].ends_with('#');
        let (range, written) = match picture {
            Some((range, mut picture)) => {
                picture.label = Some(name.clone());
                (range, picture::write(&picture))
            }
            None if hashed || target.kind == TargetKind::Heading => {
                (target.to..target.to, format!(" <{name}>"))
            }
            None => return Err(EditError::Protected),
        };
        let after = self.rewrite_at(range, written, at)?;
        Ok((name, after))
    }

    fn add_link(&mut self, at: usize, target: usize, show: Show) -> Result<usize, EditError> {
        let target = references(self.text())
            .targets
            .into_iter()
            .find(|t| t.from == target)
            .ok_or(EditError::Protected)?;
        let fits = target.kind != TargetKind::Bookmark || show == Show::Page;
        if !fits || self.text().get(..at).is_none() {
            return Err(EditError::Protected);
        }
        self.check(at)?;
        let steps = self.undo_steps();
        let (name, at) = self.labelled(&target, at)?;
        let mut written = link_code(&name, show, target.kind);
        let mut end = at + written.len();
        if self.text()[at..].starts_with(['.', '(', '[']) {
            written.push(';');
        }
        self.splice(at..at, written, at, end)?;
        let mut numbering = numbering_of(self.text());
        if show == Show::Number && target.kind == TargetKind::Heading && !numbering.headings {
            numbering.headings = true;
            end = self.set_up(numbering, end)?;
        }
        self.join_from(steps);
        Ok(end)
    }

    fn insert_block(&mut self, at: usize, code: &str) -> Result<usize, EditError> {
        if self.text().get(..at).is_none() {
            return Err(EditError::Protected);
        }
        let eol = self.line_ending();
        let line = self.text()[..at].rfind('\n').map_or(0, |i| i + 1);
        self.check(line)?;
        let written = format!("{code}{eol}{eol}");
        let after = at + written.len();
        self.splice(line..line, written, at, after)?;
        Ok(after)
    }

    fn insert_note(&mut self, at: usize, kind: NoteKind, text: &str) -> Result<usize, EditError> {
        if !markup(text) || self.text().get(..at).is_none() {
            return Err(EditError::Protected);
        }
        self.check(at)?;
        let steps = self.undo_steps();
        let mut written = write_note(kind, text);
        let mut end = at + written.len();
        if self.text()[at..].starts_with(['.', '(', '[']) {
            written.push(';');
        }
        self.splice(at..at, written, at, end)?;
        if kind == NoteKind::End {
            let eol = self.line_ending();
            if !self.text().contains(LIST[2]) {
                let gap = if self.text().ends_with('\n') {
                    eol.to_owned()
                } else {
                    eol.repeat(2)
                };
                let list = format!("{gap}{}{eol}", LIST.join(eol));
                let len = self.text().len();
                self.splice(len..len, list, end, end)?;
            }
            if block_range(self.text()).is_none() {
                let block = format!("{}{eol}{eol}", DEFINITIONS.join(eol));
                end += block.len();
                self.splice(0..0, block, end, end)?;
            }
        }
        self.join_from(steps);
        Ok(end)
    }

    fn remove_reference(&mut self, at: usize, cursor: usize) -> Result<usize, EditError> {
        let found = references(self.text());
        if let Some(contents) = found.contents.iter().find(|c| c.from == at) {
            let mut range = contents.from..contents.to;
            // A list alone on its lines takes the blank line after it.
            let eol = self.line_ending();
            let rest = &self.text()[range.end..];
            let alone = range.start == 0 || self.text()[..range.start].ends_with('\n');
            if alone && rest.starts_with(eol) {
                range.end += eol.len();
                if self.text()[range.end..].starts_with(eol) {
                    range.end += eol.len();
                }
            }
            return self.rewrite_at(range, String::new(), cursor);
        }
        if let Some(link) = found.links.iter().find(|l| l.from == at) {
            let range = self.with_semicolon(link.from..link.to);
            return self.rewrite_at(range, String::new(), cursor);
        }
        let note = self.note(at)?;
        let steps = self.undo_steps();
        let mut range = note.from..note.to;
        if self.text()[range.end..].starts_with(';') {
            range.end += 1;
        }
        let mut cursor = self.rewrite_at(range, String::new(), cursor)?;
        let endnotes_left = references(self.text())
            .notes
            .iter()
            .any(|n| n.kind == NoteKind::End);
        if note.kind == NoteKind::End && !endnotes_left {
            // What was added for the first endnote goes with the last, unless
            // it has been edited since.
            let eol = self.line_ending();
            let list = format!("{eol}{}{eol}", LIST.join(eol));
            if let Some(start) = self.text().find(&list) {
                cursor = self.rewrite_at(start..start + list.len(), String::new(), cursor)?;
            }
            let block = format!("{}{eol}{eol}", DEFINITIONS.join(eol));
            if let Some(start) = self.text().find(&block) {
                cursor = self.rewrite_at(start..start + block.len(), String::new(), cursor)?;
            }
        }
        self.join_from(steps);
        Ok(cursor)
    }

    /// Backspace or Delete beside a note removes the whole of it.
    pub(crate) fn remove_note(
        &mut self,
        at: usize,
        backward: bool,
    ) -> Option<Result<usize, EditError>> {
        let text = self.text();
        let note = references(text).notes.into_iter().find(|n| {
            if backward {
                n.to == at || n.to + 1 == at && text[n.to..].starts_with(';')
            } else {
                n.from == at
            }
        })?;
        Some(self.remove_reference(note.from, at))
    }
}
