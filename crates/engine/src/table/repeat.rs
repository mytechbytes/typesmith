//! Rows that repeat for each item of a list in the data, with headings and
//! subtotals for groups. They are written as one `..dc-rows(..)` argument, the
//! cells of each row staying ordinary cells.

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, SyntaxKind};

use super::{Cell, Table, cell};
use crate::data::is_path;
use crate::picture::quoted;

const LAMBDA: &str = "(data-field, dc-get, dc-agg) => ";
const PARAMS: &str = "(data-field, dc-get, dc-agg) => (";

/// One row of the block, in the order they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    Head(u8),
    Row,
    /// The inner group's subtotal comes before the outer one's.
    Foot(std::cmp::Reverse<u8>),
    /// A row put inside the block, which cannot be written.
    Broken,
}

impl Part {
    pub(super) fn foot(level: u8) -> Part {
        Part::Foot(std::cmp::Reverse(level))
    }

    pub(super) fn name(self) -> String {
        match self {
            Part::Head(level) => format!("head{level}"),
            Part::Row => "row".into(),
            Part::Foot(level) => format!("foot{}", level.0),
            Part::Broken => "broken".into(),
        }
    }

    fn named(name: &str) -> Option<Part> {
        [
            Part::Head(1),
            Part::Head(2),
            Part::Row,
            Part::foot(2),
            Part::foot(1),
        ]
        .into_iter()
        .find(|p| p.name() == name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Repeat {
    pub list: String,
    /// The fields rows are grouped by, outermost first.
    pub by: Vec<String>,
    /// Shown across the table when the list is empty, as markup.
    pub empty: String,
    /// The table row the first part is.
    pub start: usize,
    pub parts: Vec<Part>,
}

/// The text of markup that only escapes characters, as written here.
fn plain(markup: &str) -> String {
    let mut chars = markup.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        out.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    out
}

/// The grouping asked for at one level.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Group {
    pub by: String,
    pub head: bool,
    pub foot: bool,
}

/// What a table repeats, for the panel.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RepeatState {
    pub list: String,
    pub empty: String,
    pub groups: Vec<GroupState>,
    /// The part the caret's row is, such as `row` or `head1`.
    pub part: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GroupState {
    pub by: String,
    pub head: bool,
    pub foot: bool,
}

impl Repeat {
    pub(super) fn rows(&self) -> std::ops::Range<usize> {
        self.start..self.start + self.parts.len()
    }

    /// The table row that repeats for each item.
    pub(super) fn detail_row(&self) -> usize {
        let detail = self.parts.iter().position(|p| *p == Part::Row);
        self.start + detail.unwrap_or(0)
    }

    pub(super) fn state(&self, row: usize) -> RepeatState {
        RepeatState {
            list: self.list.clone(),
            empty: plain(&self.empty),
            groups: (1..)
                .zip(&self.by)
                .map(|(level, by)| GroupState {
                    by: by.clone(),
                    head: self.parts.contains(&Part::Head(level)),
                    foot: self.parts.contains(&Part::foot(level)),
                })
                .collect(),
            part: self
                .rows()
                .contains(&row)
                .then(|| self.parts[row - self.start].name()),
        }
    }

    fn by_list(&self) -> String {
        let names: String = self.by.iter().map(|b| format!("{}, ", quoted(b))).collect();
        format!("({})", names.trim_end_matches(' '))
    }

    /// The number of rows the block comes to, as Typst, for shading.
    pub(super) fn count(&self, hidden: Option<&str>) -> String {
        let per = |level: u8| {
            usize::from(self.parts.contains(&Part::Head(level)))
                + usize::from(self.parts.contains(&Part::foot(level)))
        };
        format!(
            "dc-count({}, {}, ({}, {}){})",
            quoted(&self.list),
            self.by_list(),
            per(1),
            per(2),
            hidden.map_or(String::new(), |test| format!(", hidden: dc-get => {test}"))
        )
    }

    pub(super) fn write(&self, columns: usize, rows: &[Vec<String>]) -> Vec<String> {
        let mut lines = vec![
            "  ..dc-rows(".to_owned(),
            format!("    {},", quoted(&self.list)),
        ];
        if !self.by.is_empty() {
            lines.push(format!("    by: {},", self.by_list()));
        }
        lines.push(format!("    columns: {columns},"));
        lines.push(format!("    empty: [{}],", self.empty));
        for (part, cells) in self.parts.iter().zip(rows) {
            // A row that may be left out is already one call.
            if let [only] = cells.as_slice()
                && let Some(call) = only.strip_prefix("..")
            {
                lines.push(format!("    {}: {LAMBDA}{call}", part.name()));
                continue;
            }
            lines.push(format!("    {}: {PARAMS}", part.name()));
            lines.push(format!("      {}", cells.join(" ")));
            lines.push("    ),".to_owned());
        }
        lines.push("  ),".to_owned());
        lines
    }
}

/// Reads `..dc-rows(..)`: the settings, and the cells of each row.
pub(super) fn read(node: &LinkedNode, text: &str) -> Option<(Repeat, Vec<Vec<Cell>>)> {
    let call = node
        .children()
        .find(|c| c.kind() == SyntaxKind::FuncCall && text[c.range()].starts_with("dc-rows("))?;
    let args = call.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let mut repeat = Repeat {
        list: String::new(),
        by: Vec::new(),
        empty: String::new(),
        start: 0,
        parts: Vec::new(),
    };
    let mut rows = Vec::new();
    for child in args.children() {
        match child.kind() {
            SyntaxKind::Str if repeat.list.is_empty() => {
                repeat.list = child.get().cast::<ast::Str>()?.get().to_string();
            }
            SyntaxKind::Named => {
                let named = child.get().cast::<ast::Named>()?;
                let value = child.children().next_back()?;
                match named.name().as_str() {
                    "columns" => {}
                    "empty" if value.kind() == SyntaxKind::ContentBlock => {
                        let range = value.range();
                        repeat.empty = text[range.start + 1..range.end - 1].to_owned();
                    }
                    "by" => {
                        let ast::Expr::Array(array) = named.expr() else {
                            return None;
                        };
                        for item in array.items() {
                            let ast::ArrayItem::Pos(ast::Expr::Str(name)) = item else {
                                return None;
                            };
                            repeat.by.push(name.get().to_string());
                        }
                    }
                    name => {
                        let part = Part::named(name)?;
                        if !text[value.range()].starts_with(LAMBDA) {
                            return None;
                        }
                        // The array or call is the last thing in the function.
                        let body = value.children().next_back()?;
                        if body.kind() == SyntaxKind::FuncCall {
                            repeat.parts.push(part);
                            rows.push(super::hidden_call(&body, text)?);
                            continue;
                        }
                        if !text[value.range()].starts_with(PARAMS) {
                            return None;
                        }
                        let mut cells = Vec::new();
                        for item in body.children() {
                            match item.kind() {
                                SyntaxKind::LeftParen
                                | SyntaxKind::RightParen
                                | SyntaxKind::Comma
                                | SyntaxKind::Space
                                | SyntaxKind::Parbreak => {}
                                _ => cells.push(cell(&item, text)?),
                            }
                        }
                        repeat.parts.push(part);
                        rows.push(cells);
                    }
                }
            }
            SyntaxKind::LeftParen
            | SyntaxKind::RightParen
            | SyntaxKind::Comma
            | SyntaxKind::Space
            | SyntaxKind::Parbreak => {}
            _ => return None,
        }
    }
    let valid = is_path(&repeat.list)
        && repeat.by.len() <= 2
        && repeat.by.iter().all(|b| is_path(b))
        && repeat.parts.contains(&Part::Row)
        && repeat.parts.windows(2).all(|p| p[0] < p[1]);
    valid.then_some((repeat, rows))
}

impl Table {
    /// Rows of the block stay whole rows of the body, side by side.
    pub(super) fn repeat_sound(&self) -> bool {
        let Some(repeat) = &self.repeat else {
            return true;
        };
        let rows = repeat.rows();
        rows.start >= self.header
            && rows.end <= self.height() - self.footer
            && repeat.parts.windows(2).all(|p| p[0] < p[1])
            && repeat.parts.iter().filter(|p| **p == Part::Row).count() == 1
            && !repeat.parts.contains(&Part::Broken)
            && self.cells.iter().all(|c| {
                if rows.contains(&c.row) {
                    c.rows == 1
                } else {
                    c.row >= rows.end || c.row + c.rows <= rows.start
                }
            })
    }

    /// Ends the repetition, taking the headings and subtotals away.
    pub(super) fn stop_repeating(&mut self) {
        let Some(repeat) = self.repeat.take() else {
            return;
        };
        for (at, part) in repeat.parts.iter().enumerate().rev() {
            if *part != Part::Row {
                self.delete_row(repeat.start + at);
            }
        }
    }

    /// Repeats the row `row`, or changes how a repeating block is set up.
    /// Returns the row that repeats.
    pub(super) fn set_repeat(
        &mut self,
        row: usize,
        list: &str,
        groups: &[Group],
        empty: &str,
    ) -> Option<usize> {
        let valid = is_path(list) && groups.len() <= 2 && groups.iter().all(|g| is_path(&g.by));
        if !valid {
            return None;
        }
        let mut repeat = match self.repeat.take() {
            Some(repeat) => repeat,
            None => {
                let body = self.header..self.height() - self.footer;
                if !body.contains(&row) {
                    return None;
                }
                Repeat {
                    list: String::new(),
                    by: Vec::new(),
                    empty: String::new(),
                    start: row,
                    parts: vec![Part::Row],
                }
            }
        };
        let wanted: Vec<Part> = (1..)
            .zip(groups)
            .flat_map(|(level, g)| {
                [
                    g.head.then_some(Part::Head(level)),
                    g.foot.then_some(Part::foot(level)),
                ]
            })
            .flatten()
            .chain([Part::Row])
            .collect();
        // With the repetition set aside, rows move as in any table.
        for at in (0..repeat.parts.len()).rev() {
            if !wanted.contains(&repeat.parts[at]) {
                self.delete_row(repeat.start + at);
                repeat.parts.remove(at);
            }
        }
        for part in &wanted {
            if repeat.parts.contains(part) {
                continue;
            }
            let at = repeat.parts.iter().filter(|p| *p < part).count();
            let detail = repeat.parts.iter().position(|p| *p == Part::Row)?;
            let new = repeat.start + at;
            let like = repeat.start + detail;
            self.insert_row(new, like);
            repeat.parts.insert(at, *part);
            self.label(new, *part);
        }
        repeat.list = list.to_owned();
        repeat.by = groups.iter().map(|g| g.by.clone()).collect();
        repeat.empty = crate::document::escape("", empty, "");
        let detail = repeat.parts.iter().position(|p| *p == Part::Row)?;
        let row = repeat.start + detail;
        self.repeat = Some(repeat);
        Some(row)
    }

    /// What a new heading or subtotal row starts with.
    fn label(&mut self, row: usize, part: Part) {
        let width = self.width();
        if let Part::Head(_) = part {
            self.cells.retain(|c| c.row != row || c.column == 0);
        }
        let Some(first) = self.cells.iter_mut().find(|c| c.row == row) else {
            return;
        };
        match part {
            Part::Head(_) => {
                first.columns = width;
                first.body = "*#data-field(\"group.key\")*".into();
            }
            Part::Foot(_) => first.body = "*Subtotal*".into(),
            _ => {}
        }
        self.cells.sort_by_key(|c| (c.row, c.column));
    }
}
