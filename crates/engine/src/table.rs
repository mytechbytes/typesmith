//! Tables. A simple `#table` (plain cells, header and footer) can have its rows
//! and columns changed, and is rewritten in one layout when that happens. Cell
//! text stays exactly as written. Anything else is left to the Source view.

use std::collections::BTreeMap;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::component::{self, Kind};
use crate::condition;
use crate::document::{Document, Edit, EditError};
use crate::format::{FormatOp, styles_of};
use crate::header;
use crate::picture::measure;
use crate::reference;

mod clip;
mod repeat;
pub use clip::{ClipCell, TableClip, table_copy};
pub use repeat::{Group, GroupState, RepeatState};

#[derive(Debug, Clone, PartialEq)]
struct Cell {
    row: usize,
    column: usize,
    rows: usize,
    columns: usize,
    /// What is between its brackets.
    body: String,
    /// Settings of a `table.cell`, other than its spans.
    args: Vec<String>,
    /// Where the body is, or `None` for a slot the source leaves empty.
    source: Option<Range<usize>>,
    /// The text colour it takes under a condition.
    colour: Option<Rule>,
    /// The condition under which its row is left out.
    hide: Option<String>,
}

impl Cell {
    fn empty(row: usize, column: usize) -> Cell {
        Cell {
            row,
            column,
            rows: 1,
            columns: 1,
            body: String::new(),
            args: Vec::new(),
            source: None,
            colour: None,
            hide: None,
        }
    }

    fn covers(&self, row: usize, column: usize) -> bool {
        (self.row..self.row + self.rows).contains(&row)
            && (self.column..self.column + self.columns).contains(&column)
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Table {
    /// The width of each column, as written.
    widths: Vec<String>,
    /// The height of each row.
    heights: Vec<String>,
    /// Other settings, kept as written.
    args: Vec<String>,
    header_args: Vec<String>,
    footer_args: Vec<String>,
    /// In reading order. Together they fill every slot once.
    cells: Vec<Cell>,
    header: usize,
    footer: usize,
    /// Fill of the first row, and of every other body row.
    shade: Option<String>,
    band: Option<String>,
    /// Rows of the body that repeat for each item of a list.
    repeat: Option<repeat::Repeat>,
}

pub(crate) struct Found {
    /// From the `#` to the closing bracket.
    pub range: Range<usize>,
    table: Table,
}

/// A cell of a table and where it sits.
#[derive(Debug, Clone)]
pub(crate) struct Written {
    pub body: Range<usize>,
    pub table: usize,
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
    /// Drawn once for each item, so more than once on a page.
    pub repeated: bool,
}

impl Found {
    pub(crate) fn cells(&self) -> impl Iterator<Item = Written> + '_ {
        self.table.cells.iter().filter_map(|c| {
            Some(Written {
                body: c.source.clone()?,
                table: self.range.start,
                row: c.row,
                column: c.column,
                rows: c.rows,
                columns: c.columns,
                repeated: self
                    .table
                    .repeat
                    .as_ref()
                    .is_some_and(|r| r.rows().contains(&c.row)),
            })
        })
    }
}

/// Where the caret is in a table.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableState {
    pub rows: usize,
    pub columns: usize,
    /// Counted from zero, header rows included.
    pub row: usize,
    pub column: usize,
    pub header_rows: usize,
    pub footer_rows: usize,
    pub repeat_header: bool,
    /// The caret is in a list, where Enter adds an item.
    pub in_list: bool,
    /// The cell covers more than one slot.
    pub merged: bool,
    pub column_width: String,
    pub row_height: String,
    /// Of the page's text width.
    pub percent: u32,
    /// Fill of every other body row.
    pub band: Option<String>,
    /// The cell's own settings, `None` where it follows the table.
    pub fill: Option<String>,
    pub align: Option<String>,
    pub vertical: Option<String>,
    pub padding: Option<String>,
    pub repeat: Option<RepeatState>,
    pub repeat_footer: bool,
    pub text_when: Option<Rule>,
    pub fill_when: Option<Rule>,
    pub hidden_when: Option<String>,
    pub hidden_rows: Vec<HiddenRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HiddenRow {
    pub row: usize,
    pub when: String,
}

/// A line along a cell's edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// In points.
    pub width: f64,
    pub color: String,
    /// `solid`, `dashed` or `dotted`.
    pub style: String,
}

/// An edge of a selection of cells, or the lines between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
    InsideH,
    InsideV,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CellMove {
    Next,
    Previous,
    Down,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TableOp {
    Insert {
        at: usize,
        rows: usize,
        columns: usize,
        header_rows: usize,
        footer_rows: usize,
        /// Of the page's text width.
        percent: u32,
        look: TableLook,
    },
    InsertRow {
        at: usize,
        below: bool,
    },
    InsertColumn {
        at: usize,
        right: bool,
    },
    DeleteRow {
        at: usize,
    },
    DeleteColumn {
        at: usize,
    },
    Delete {
        at: usize,
    },
    /// Makes the rows down to the caret's the header, or ends it above them.
    Header {
        at: usize,
        on: bool,
    },
    /// Makes the caret's row and those below the footer, or starts it below.
    Footer {
        at: usize,
        on: bool,
    },
    Repeat {
        at: usize,
        on: bool,
    },
    Move {
        at: usize,
        to: CellMove,
    },
    /// Joins the cells from the one at `at` to the one at `to`.
    Merge {
        at: usize,
        to: usize,
    },
    Split {
        at: usize,
    },
    /// Empties the cells from `at` to `to`.
    Clear {
        at: usize,
        to: usize,
    },
    /// Sets the width of the columns, or height of the rows, from `at` to `to`.
    Size {
        at: usize,
        to: usize,
        width: Option<String>,
        height: Option<String>,
    },
    /// Gives every column, or row, the same share.
    Distribute {
        at: usize,
        columns: bool,
    },
    /// Sizes every column and row to what it holds.
    AutoFit {
        at: usize,
    },
    /// Sets the columns in proportion to these widths, as dragged.
    Columns {
        at: usize,
        widths: Vec<f64>,
    },
    /// Sets one row's height in points, as dragged.
    Row {
        at: usize,
        row: usize,
        height: f64,
    },
    Width {
        at: usize,
        percent: u32,
    },
    /// Settings of the cells from `at` to `to`. A missing one is left alone,
    /// and an empty one goes back to following the table.
    Style {
        at: usize,
        to: usize,
        /// `#rrggbb` or `none`.
        fill: Option<String>,
        align: Option<String>,
        vertical: Option<String>,
        padding: Option<String>,
    },
    /// Draws, or with no line removes, the given edges.
    Borders {
        at: usize,
        to: usize,
        edges: BTreeMap<Edge, Option<Line>>,
    },
    /// Shades every other body row.
    Band {
        at: usize,
        color: Option<String>,
    },
    /// Pastes cells over those from `at` to `to`, or as a new table where
    /// `at` is not in one.
    Paste {
        at: usize,
        to: usize,
        clip: TableClip,
    },
    /// Repeats the row at `at` for each item of `list`, or changes how, or
    /// with no list stops. `file` is used if the document names no data yet.
    Rows {
        at: usize,
        list: Option<String>,
        groups: Vec<Group>,
        empty: String,
        file: String,
    },
    /// Colours the cells from `at` to `to`, or leaves their rows out, when a
    /// formula holds. With no formula, takes the conditions away.
    When {
        at: usize,
        to: usize,
        whole_row: bool,
        when: Option<String>,
        colour: Option<String>,
        fill: Option<String>,
        hide: bool,
        file: String,
    },
    /// Shows a row again, which cannot be clicked while it is left out.
    Unhide {
        at: usize,
        row: usize,
    },
    /// Prints the footer on every page, or only after the last row.
    RepeatFooter {
        at: usize,
        on: bool,
    },
    /// Formats all the text of the cells from `at` to `to`.
    Format {
        at: usize,
        to: usize,
        format: FormatOp,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TableLook {
    Grid,
    NoBorders,
    ShadedHeader,
}

const NO_REPEAT: &str = "repeat: false";
const COLOUR: &str = "#set text(fill: rgb(\"";
const HIDE: &str = "dc-hide(";

/// A colour a cell takes when a formula holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rule {
    pub when: String,
    pub colour: String,
}

/// The rule written at the start of a cell, and its length.
fn colour_rule(body: &str) -> Option<(Rule, usize)> {
    let rest = body.strip_prefix(COLOUR)?;
    let colour = rest.get(..rest.find('"')?)?;
    let rest = rest[colour.len()..].strip_prefix("\")) if ")?;
    let (when, used) = condition::read_test(rest)?;
    rest[used..].strip_prefix(';')?;
    let rule = Rule {
        when,
        colour: colour.to_owned(),
    };
    let written = colour_prefix(&rule)?;
    (is_colour(colour) && body.starts_with(&written)).then_some((rule, written.len()))
}

fn colour_prefix(rule: &Rule) -> Option<String> {
    let test = condition::test(&rule.when)?;
    Some(format!("{COLOUR}{}\")) if {test};", rule.colour))
}

/// A conditional fill, over the fill the cell has otherwise.
fn fill_rule(value: &str) -> Option<(Rule, &str)> {
    let rest = value.strip_prefix("if ")?;
    let (when, used) = condition::read_test(rest)?;
    let rest = rest[used..].strip_prefix(" { rgb(\"")?;
    let colour = rest.get(..rest.find('"')?)?;
    let other = rest[colour.len()..]
        .strip_prefix("\") } else { ")?
        .strip_suffix(" }")?;
    let rule = Rule {
        when,
        colour: colour.to_owned(),
    };
    Some((rule, other))
}

fn set_fill_rule(args: &mut Vec<String>, rule: Option<&Rule>) -> Option<()> {
    let current = setting(args, "fill").map(str::to_owned);
    let other = match current.as_deref() {
        Some(value) => fill_rule(value)
            .map_or(value, |(_, other)| other)
            .to_owned(),
        None => "auto".to_owned(),
    };
    let value = match rule {
        Some(rule) => {
            let test = condition::test(&rule.when)?;
            let colour = &rule.colour;
            Some(format!(
                "if {test} {{ rgb(\"{colour}\") }} else {{ {other} }}"
            ))
        }
        None => Some(other).filter(|o| o != "auto"),
    };
    set(args, "fill", value);
    Some(())
}

/// Reads `..dc-hide(test, (cells))`, the cells of rows that may be left out.
fn hidden(node: &LinkedNode, text: &str) -> Option<Vec<Cell>> {
    let call = node
        .children()
        .find(|c| c.kind() == SyntaxKind::FuncCall && text[c.range()].starts_with(HIDE))?;
    hidden_call(&call, text)
}

fn hidden_call(call: &LinkedNode, text: &str) -> Option<Vec<Cell>> {
    let rest = text[call.range()].strip_prefix(HIDE)?;
    let (when, _) = condition::read_test(rest)?;
    let array = call
        .children()
        .find(|c| c.kind() == SyntaxKind::Args)?
        .children()
        .find(|c| c.kind() == SyntaxKind::Array)?;
    let mut cells = Vec::new();
    for item in array.children() {
        match item.kind() {
            SyntaxKind::LeftParen | SyntaxKind::RightParen => {}
            SyntaxKind::Comma | SyntaxKind::Space | SyntaxKind::Parbreak => {}
            _ => {
                let mut found = cell(&item, text)?;
                found.hide = Some(when.clone());
                cells.push(found);
            }
        }
    }
    Some(cells)
}

fn hide_test(cells: &[&Cell]) -> Option<String> {
    cells
        .iter()
        .find_map(|c| c.hide.as_deref())
        .and_then(condition::test)
}

/// A selection of slots, the far edges not included.
#[derive(Debug, Clone, Copy)]
struct Area {
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
}

impl Area {
    fn holds(&self, cell: &Cell) -> bool {
        (self.top..self.bottom).contains(&cell.row)
            && (self.left..self.right).contains(&cell.column)
    }
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// The value of a named setting.
fn setting<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .find_map(|a| a.strip_prefix(name)?.trim_start().strip_prefix(':'))
        .map(str::trim)
}

/// Replaces a named setting in place, adds it, or removes it.
fn set(args: &mut Vec<String>, name: &str, value: Option<String>) {
    let at = args.iter().position(|a| {
        a.strip_prefix(name)
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
    });
    match (at, value.map(|v| format!("{name}: {v}"))) {
        (Some(at), Some(written)) => args[at] = written,
        (Some(at), None) => drop(args.remove(at)),
        (None, Some(written)) => args.push(written),
        (None, None) => {}
    }
}

/// The parts of `text` between commas that are not inside brackets or quotes.
fn split_top(text: &str) -> Vec<&str> {
    let (mut depth, mut quoted, mut start) = (0i32, false, 0);
    let mut parts = Vec::new();
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' | '[' | '{' if !quoted => depth += 1,
            ')' | ']' | '}' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                parts.push(text[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts.retain(|p| !p.is_empty());
    parts
}

/// What a cell's `stroke` says for each side.
fn sides(value: Option<&str>) -> [Option<String>; 4] {
    let Some(value) = value else {
        return Default::default();
    };
    let named: Option<Vec<(usize, &str)>> = value
        .strip_prefix('(')
        .and_then(|v| v.strip_suffix(')'))
        .and_then(|inner| {
            split_top(inner)
                .into_iter()
                .map(|part| {
                    let (name, value) = part.split_once(':')?;
                    let side = SIDES.iter().position(|s| *s == name.trim())?;
                    Some((side, value.trim()))
                })
                .collect()
        });
    match named {
        Some(named) => {
            let mut out: [Option<String>; 4] = Default::default();
            for (side, value) in named {
                out[side] = Some(value.to_owned());
            }
            out
        }
        // One stroke for all four.
        None => std::array::from_fn(|_| Some(value.to_owned())),
    }
}

fn set_side(args: &mut Vec<String>, side: usize, value: Option<String>) {
    let mut all = sides(setting(args, "stroke"));
    all[side] = value;
    let written: Vec<String> = SIDES
        .iter()
        .zip(&all)
        .filter_map(|(name, v)| Some(format!("{name}: {}", v.as_ref()?)))
        .collect();
    let value = (!written.is_empty()).then(|| format!("({})", written.join(", ")));
    set(args, "stroke", value);
}

fn is_colour(value: &str) -> bool {
    value
        .strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The colour in `rgb("..")`, or `none`.
fn colour_of(value: &str) -> Option<String> {
    if value == "none" {
        return Some(value.to_owned());
    }
    let inner = value.strip_prefix("rgb(\"")?.strip_suffix("\")")?;
    is_colour(inner).then(|| inner.to_owned())
}

fn stroke(line: &Option<Line>) -> Option<String> {
    let Some(line) = line else {
        return Some("none".to_owned());
    };
    let paint = format!("rgb(\"{}\")", line.color);
    if !is_colour(&line.color) || !(0.1..=20.0).contains(&line.width) {
        return None;
    }
    let width = rounded(line.width);
    match line.style.as_str() {
        "solid" => Some(format!("{width}pt + {paint}")),
        "dashed" | "dotted" => Some(format!(
            "(paint: {paint}, thickness: {width}pt, dash: \"{}\")",
            line.style
        )),
        _ => None,
    }
}

const HORIZONTAL: [&str; 5] = ["left", "center", "right", "start", "end"];
const VERTICAL: [&str; 3] = ["top", "horizon", "bottom"];

fn axis<'a>(align: Option<&'a str>, names: &[&str]) -> Option<&'a str> {
    align?.split('+').map(str::trim).find(|p| names.contains(p))
}

/// The two fills of a `fill` function this module writes.
fn fills(value: &str) -> Option<(Option<String>, Option<String>)> {
    let mut rest = value.strip_prefix("(_, y) => ")?;
    let (mut shade, mut band) = (None, None);
    let colour = |rest: &str| -> Option<(String, usize)> {
        let inner = rest.strip_prefix("{ rgb(\"")?;
        let end = inner.find("\") }")?;
        is_colour(&inner[..end]).then(|| (inner[..end].to_owned(), 7 + end + 4))
    };
    loop {
        if let Some(after) = rest.strip_prefix("if y == 0 ") {
            let (found, used) = colour(after)?;
            shade = Some(found);
            rest = &after[used..];
        } else {
            let after = rest.strip_prefix("if y >= ")?;
            let after = &after[after.find("calc.odd(y - ")?..];
            let after = &after[after.find(") ")? + 2..];
            let (found, used) = colour(after)?;
            band = Some(found);
            rest = &after[used..];
        }
        if rest.is_empty() {
            return Some((shade, band));
        }
        rest = rest.strip_prefix(" else ")?;
    }
}

impl Table {
    /// The `fill` setting for the first row and alternate rows.
    fn fill_function(&self) -> Option<String> {
        let rgb = |c: &str| format!("{{ rgb(\"{c}\") }}");
        let [_, first, end, _] = self.sections();
        // With repeating rows the body's length is only known when printed.
        // Rows left out shorten the body.
        let mut gone = String::new();
        for row in first..end {
            if self
                .repeat
                .as_ref()
                .is_some_and(|r| r.rows().contains(&row))
            {
                continue;
            }
            let cells: Vec<_> = self.cells.iter().filter(|c| c.row == row).collect();
            if let Some(test) = hide_test(&cells) {
                gone.push_str(&format!(" - int({test})"));
            }
        }
        let end = match &self.repeat {
            Some(repeat) => {
                let detail = repeat.detail_row();
                let cells: Vec<_> = self.cells.iter().filter(|c| c.row == detail).collect();
                format!(
                    "{} + {}{gone}",
                    end - repeat.parts.len(),
                    repeat.count(hide_test(&cells).as_deref())
                )
            }
            None => format!("{end}{gone}"),
        };
        let mut branches = Vec::new();
        if let Some(band) = &self.band {
            branches.push(format!(
                "if y >= {first} and y < {end} and calc.odd(y - {first}) {}",
                rgb(band)
            ));
        }
        if let Some(shade) = &self.shade {
            branches.push(format!("if y == 0 {}", rgb(shade)));
        }
        (!branches.is_empty()).then(|| format!("fill: (_, y) => {}", branches.join(" else ")))
    }

    /// The settings of the cells along a row or column.
    fn styles_along(&self, row: Option<usize>, column: Option<usize>) -> Vec<Vec<String>> {
        let count = if row.is_some() {
            self.width()
        } else {
            self.height()
        };
        (0..count)
            .map(|i| {
                self.covering(row.unwrap_or(i), column.unwrap_or(i))
                    .map(|c| self.cells[c].args.clone())
                    .unwrap_or_default()
            })
            .collect()
    }

    fn set_borders(&mut self, area: Area, edges: &BTreeMap<Edge, Option<Line>>) -> Option<()> {
        let mut changes = Vec::new();
        for (index, cell) in self.cells.iter().enumerate() {
            let (bottom, right) = (cell.row + cell.rows, cell.column + cell.columns);
            if cell.row < area.top
                || bottom > area.bottom
                || cell.column < area.left
                || right > area.right
            {
                continue;
            }
            let chosen = [
                (cell.row == area.top, Edge::Top, Edge::InsideH),
                (right == area.right, Edge::Right, Edge::InsideV),
                (bottom == area.bottom, Edge::Bottom, Edge::InsideH),
                (cell.column == area.left, Edge::Left, Edge::InsideV),
            ];
            for (side, (outer, edge, inside)) in chosen.into_iter().enumerate() {
                if let Some(line) = edges.get(if outer { &edge } else { &inside }) {
                    changes.push((index, side, stroke(line)?));
                }
            }
        }
        // The cell across each line must agree, or its own setting could win.
        let mut across = Vec::new();
        for (index, side, value) in &changes {
            let cell = &self.cells[*index];
            let (bottom, right) = (cell.row + cell.rows, cell.column + cell.columns);
            for (other, next) in self.cells.iter().enumerate() {
                let meets_columns = next.column < right && next.column + next.columns > cell.column;
                let meets_rows = next.row < bottom && next.row + next.rows > cell.row;
                let meets = match side {
                    0 => next.row + next.rows == cell.row && meets_columns,
                    1 => next.column == right && meets_rows,
                    2 => next.row == bottom && meets_columns,
                    _ => next.column + next.columns == cell.column && meets_rows,
                };
                if !meets {
                    continue;
                }
                let within = if side % 2 == 0 {
                    next.column >= area.left && next.column + next.columns <= area.right
                } else {
                    next.row >= area.top && next.row + next.rows <= area.bottom
                };
                // A longer neighbour only gives up its own setting.
                across.push((other, (side + 2) % 4, within.then(|| value.clone())));
            }
        }
        for (index, side, value) in across {
            set_side(&mut self.cells[index].args, side, value);
        }
        for (index, side, value) in changes {
            set_side(&mut self.cells[index].args, side, Some(value));
        }
        Some(())
    }

    fn height(&self) -> usize {
        self.heights.len()
    }

    fn width(&self) -> usize {
        self.widths.len()
    }

    fn covering(&self, row: usize, column: usize) -> Option<usize> {
        self.cells.iter().position(|c| c.covers(row, column))
    }

    /// Puts empty cells in the slots nothing covers, and restores the order.
    fn fill(&mut self) {
        for row in 0..self.height() {
            for column in 0..self.width() {
                if self.covering(row, column).is_none() {
                    self.cells.push(Cell::empty(row, column));
                }
            }
        }
        self.cells.sort_by_key(|c| (c.row, c.column));
    }

    /// The area from one cell to another, grown until it cuts no merged cell.
    fn area(&self, a: usize, b: usize) -> Area {
        let (a, b) = (&self.cells[a], &self.cells[b]);
        let mut area = Area {
            top: a.row.min(b.row),
            left: a.column.min(b.column),
            bottom: (a.row + a.rows).max(b.row + b.rows),
            right: (a.column + a.columns).max(b.column + b.columns),
        };
        loop {
            let mut grown = false;
            for c in &self.cells {
                let (bottom, right) = (c.row + c.rows, c.column + c.columns);
                let touches = c.row < area.bottom
                    && bottom > area.top
                    && c.column < area.right
                    && right > area.left;
                let inside = c.row >= area.top
                    && bottom <= area.bottom
                    && c.column >= area.left
                    && right <= area.right;
                if touches && !inside {
                    area = Area {
                        top: area.top.min(c.row),
                        left: area.left.min(c.column),
                        bottom: area.bottom.max(bottom),
                        right: area.right.max(right),
                    };
                    grown = true;
                }
            }
            if !grown {
                return area;
            }
        }
    }

    /// The first row of the header, body and footer, and the end.
    fn sections(&self) -> [usize; 4] {
        let end = self.height();
        [0, self.header, end - self.footer, end]
    }

    fn insert_row(&mut self, new: usize, like: usize) {
        let styles = self.styles_along(Some(like), None);
        if let Some(repeat) = &mut self.repeat {
            if new <= repeat.start {
                repeat.start += 1;
            } else if new < repeat.rows().end {
                repeat
                    .parts
                    .insert(new - repeat.start, repeat::Part::Broken);
            }
        }
        // A row inserted inside the header or footer belongs to it.
        if like < self.header {
            self.header += 1;
        } else if like >= self.height() - self.footer {
            self.footer += 1;
        }
        for c in &mut self.cells {
            if c.row >= new {
                c.row += 1;
            } else if c.row + c.rows > new {
                c.rows += 1;
            }
        }
        self.heights.insert(new, "auto".to_owned());
        let spanned: Vec<bool> = (0..self.width())
            .map(|c| self.covering(new, c).is_some())
            .collect();
        self.fill();
        for c in &mut self.cells {
            if c.row == new && !spanned[c.column] {
                c.args = styles[c.column].clone();
            }
        }
    }

    fn delete_row(&mut self, row: usize) {
        if let Some(repeat) = &mut self.repeat {
            if row < repeat.start {
                repeat.start -= 1;
            } else if repeat.rows().contains(&row) {
                repeat.parts.remove(row - repeat.start);
            }
        }
        if row < self.header {
            self.header -= 1;
        } else if row >= self.height() - self.footer {
            self.footer -= 1;
        }
        self.cells.retain(|c| !(c.row == row && c.rows == 1));
        for c in &mut self.cells {
            if c.row > row {
                c.row -= 1;
            } else if c.row + c.rows > row {
                c.rows -= 1;
            }
        }
        self.heights.remove(row);
        self.fill();
    }

    fn insert_column(&mut self, new: usize, like: usize) {
        let styles = self.styles_along(None, Some(like));
        for c in &mut self.cells {
            if c.column >= new {
                c.column += 1;
            } else if c.column + c.columns > new {
                c.columns += 1;
            }
        }
        let width = self.widths[like].clone();
        self.widths.insert(new, width);
        let spanned: Vec<bool> = (0..self.height())
            .map(|r| self.covering(r, new).is_some())
            .collect();
        self.fill();
        for c in &mut self.cells {
            if c.column == new && !spanned[c.row] {
                c.args = styles[c.row].clone();
            }
        }
    }

    fn delete_column(&mut self, column: usize) {
        self.cells
            .retain(|c| !(c.column == column && c.columns == 1));
        for c in &mut self.cells {
            if c.column > column {
                c.column -= 1;
            } else if c.column + c.columns > column {
                c.columns -= 1;
            }
        }
        self.widths.remove(column);
        self.fill();
    }

    /// No merged cell may reach from one section into another.
    fn sound(&self) -> bool {
        let sections = self.sections();
        let whole = self.cells.iter().all(|c| {
            sections
                .windows(2)
                .any(|s| c.row >= s[0] && c.row + c.rows <= s[1])
        });
        // A row can only be left out if nothing reaches into or out of it.
        let apart = self.cells.iter().filter(|c| c.hide.is_some()).all(|h| {
            h.row >= self.header
                && self
                    .cells
                    .iter()
                    .all(|c| !(c.row..c.row + c.rows).contains(&h.row) || c.rows == 1)
        });
        whole && apart && self.repeat_sound()
    }

    fn write(&self, eol: &str) -> String {
        let list = |values: &[String]| {
            if values.len() == 1 {
                format!("({},)", values[0])
            } else {
                format!("({})", values.join(", "))
            }
        };
        let columns = if self.widths.iter().all(|c| c == "auto") {
            self.width().to_string()
        } else {
            list(&self.widths)
        };
        let mut lines = vec!["#table(".to_owned(), format!("  columns: {columns},")];
        if self.heights.iter().any(|h| h != "auto") {
            lines.push(format!("  rows: {},", list(&self.heights)));
        }
        lines.extend(self.args.iter().map(|a| format!("  {a},")));
        lines.extend(self.fill_function().map(|a| format!("  {a},")));
        let cell = |c: &Cell| {
            let mut args = Vec::new();
            if c.columns > 1 {
                args.push(format!("colspan: {}", c.columns));
            }
            if c.rows > 1 {
                args.push(format!("rowspan: {}", c.rows));
            }
            args.extend(c.args.iter().cloned());
            let rule = c
                .colour
                .as_ref()
                .and_then(colour_prefix)
                .unwrap_or_default();
            if args.is_empty() {
                format!("[{rule}{}],", c.body)
            } else {
                format!("table.cell({})[{rule}{}],", args.join(", "), c.body)
            }
        };
        let sections = self.sections();
        let groups = [
            Some(("header", &self.header_args)),
            None,
            Some(("footer", &self.footer_args)),
        ];
        for (index, group) in groups.into_iter().enumerate() {
            let rows = sections[index]..sections[index + 1];
            if rows.is_empty() {
                continue;
            }
            let indent = if group.is_some() { "    " } else { "  " };
            if let Some((name, args)) = group {
                lines.push(format!("  table.{name}("));
                lines.extend(args.iter().map(|a| format!("    {a},")));
            }
            for row in rows {
                let written = |row: usize| -> Vec<String> {
                    let cells: Vec<_> = self.cells.iter().filter(|c| c.row == row).collect();
                    let written: Vec<_> = cells.iter().map(|c| cell(c)).collect();
                    match hide_test(&cells) {
                        Some(test) => vec![format!("..{HIDE}{test}, ({})),", written.join(" "))],
                        None => written,
                    }
                };
                if let Some(repeat) = &self.repeat
                    && repeat.rows().contains(&row)
                {
                    if row == repeat.start {
                        let block: Vec<_> = repeat.rows().map(written).collect();
                        lines.extend(repeat.write(self.width(), &block));
                    }
                    continue;
                }
                let cells = written(row);
                // A row covered by cells from above has none of its own.
                if !cells.is_empty() {
                    lines.push(format!("{indent}{}", cells.join(" ")));
                }
            }
            if group.is_some() {
                lines.push("  ),".to_owned());
            }
        }
        lines.push(")".to_owned());
        lines.join(eol)
    }
}

/// Comments outside cells would be lost by rewriting.
fn has_comment(node: &LinkedNode) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::LineComment | SyntaxKind::BlockComment
    ) || node.kind() != SyntaxKind::ContentBlock && node.children().any(|c| has_comment(&c))
}

fn body(node: &LinkedNode, text: &str) -> Cell {
    let mut inner = node.offset() + 1..node.range().end - 1;
    let colour = colour_rule(&text[inner.clone()]).map(|(rule, used)| {
        inner.start += used;
        rule
    });
    Cell {
        colour,
        body: text[inner.clone()].to_owned(),
        source: Some(inner),
        ..Cell::empty(0, 0)
    }
}

/// A `[..]` or `table.cell(..)[..]`.
fn cell(node: &LinkedNode, text: &str) -> Option<Cell> {
    if node.kind() == SyntaxKind::ContentBlock {
        return Some(body(node, text));
    }
    if node.kind() != SyntaxKind::FuncCall || !text[node.range()].starts_with("table.cell(") {
        return None;
    }
    let args = node.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let mut found: Option<Cell> = None;
    let (mut rows, mut columns, mut others) = (1, 1, Vec::new());
    for item in args.children() {
        match item.kind() {
            SyntaxKind::ContentBlock if found.is_none() => found = Some(body(&item, text)),
            SyntaxKind::Named => {
                let named = item.get().cast::<ast::Named>()?;
                let span = || match named.expr() {
                    ast::Expr::Int(n) => usize::try_from(n.get())
                        .ok()
                        .filter(|n| (1..=200).contains(n)),
                    _ => None,
                };
                match named.name().as_str() {
                    "colspan" => columns = span()?,
                    "rowspan" => rows = span()?,
                    // A cell placed by hand would not survive reordering.
                    "x" | "y" => return None,
                    _ => others.push(text[item.range()].to_owned()),
                }
            }
            SyntaxKind::LeftParen | SyntaxKind::RightParen => {}
            SyntaxKind::Comma | SyntaxKind::Space | SyntaxKind::Parbreak => {}
            _ => return None,
        }
    }
    Some(Cell {
        rows,
        columns,
        args: others,
        ..found?
    })
}

/// Places cells as Typst does, each in the next free slot. Returns the row
/// after the last one used.
fn place(table: &mut Table, cells: Vec<Cell>, first: usize) -> Option<usize> {
    let width = table.widths.len();
    let (mut at, mut end) = (first * width, first);
    for mut cell in cells {
        while table.covering(at / width, at % width).is_some() {
            at += 1;
        }
        (cell.row, cell.column) = (at / width, at % width);
        let free = (cell.column..cell.column + cell.columns)
            .all(|c| c < width && table.covering(cell.row, c).is_none());
        if !free || table.cells.len() > 4000 {
            return None;
        }
        end = end.max(cell.row + cell.rows);
        at += cell.columns;
        table.cells.push(cell);
    }
    // Slots left in the section's rows are empty.
    for row in first..end {
        for column in 0..width {
            if table.covering(row, column).is_none() {
                table.cells.push(Cell::empty(row, column));
            }
        }
    }
    Some(end)
}

/// The values of `columns` or `rows`.
fn tracks(value: &LinkedNode, named: ast::Named, text: &str) -> Option<Vec<String>> {
    Some(match named.expr() {
        ast::Expr::Int(n) => {
            vec!["auto".to_owned(); usize::try_from(n.get()).ok()?.min(100)]
        }
        ast::Expr::Array(_) => value
            .children()
            .filter(|c| c.get().cast::<ast::Expr>().is_some())
            .map(|c| text[c.range()].to_owned())
            .collect(),
        _ => vec![text[value.range()].to_owned()],
    })
}

/// Reads a simple table from the call node that starts at its name.
fn read(node: &LinkedNode, text: &str) -> Option<Table> {
    if has_comment(node) {
        return None;
    }
    let args = node.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let mut table = Table::default();
    let (mut header, mut plain, mut footer) = (Vec::new(), Vec::new(), Vec::new());
    let mut heights = Vec::new();
    // The repeating block, and the plain cells that follow it.
    let mut block: Option<(repeat::Repeat, Vec<Vec<Cell>>)> = None;
    let mut after = Vec::new();
    for child in args.children() {
        match child.kind() {
            SyntaxKind::Named => {
                let named = child.get().cast::<ast::Named>()?;
                let value = child.children().next_back()?;
                match named.name().as_str() {
                    "columns" => table.widths = tracks(&value, named, text)?,
                    "rows" => heights = tracks(&value, named, text)?,
                    _ => table.args.push(text[child.range()].to_owned()),
                }
            }
            SyntaxKind::FuncCall if !text[child.range()].starts_with("table.cell(") => {
                let name = text[child.range()].split(['(', '[']).next()?;
                let group = child.children().find(|c| c.kind() == SyntaxKind::Args)?;
                let (group_args, group_cells) = match name {
                    "table.header" if plain.is_empty() && header.is_empty() => {
                        (&mut table.header_args, &mut header)
                    }
                    "table.footer" if footer.is_empty() => (&mut table.footer_args, &mut footer),
                    _ => return None,
                };
                for item in group.children() {
                    match item.kind() {
                        SyntaxKind::Named => group_args.push(text[item.range()].to_owned()),
                        SyntaxKind::LeftParen | SyntaxKind::RightParen => {}
                        SyntaxKind::Comma | SyntaxKind::Space | SyntaxKind::Parbreak => {}
                        SyntaxKind::Spread => group_cells.extend(hidden(&item, text)?),
                        _ => group_cells.push(cell(&item, text)?),
                    }
                }
            }
            SyntaxKind::ContentBlock | SyntaxKind::FuncCall => {
                // Cells come between the header and the footer.
                if !footer.is_empty() {
                    return None;
                }
                match block {
                    Some(_) => after.push(cell(&child, text)?),
                    None => plain.push(cell(&child, text)?),
                }
            }
            SyntaxKind::Spread if footer.is_empty() => match hidden(&child, text) {
                Some(cells) if block.is_some() => after.extend(cells),
                Some(cells) => plain.extend(cells),
                None if block.is_none() => block = Some(repeat::read(&child, text)?),
                None => return None,
            },
            SyntaxKind::LeftParen
            | SyntaxKind::RightParen
            | SyntaxKind::Comma
            | SyntaxKind::Space
            | SyntaxKind::Parbreak => {}
            _ => return None,
        }
    }
    if table.widths.is_empty() {
        table.widths = vec!["auto".to_owned()];
    }
    if header.is_empty() && plain.is_empty() && footer.is_empty() && block.is_none() {
        return None;
    }
    table.header = place(&mut table, header, 0)?;
    let first = table.header;
    let mut body = place(&mut table, plain, first)?;
    if let Some((mut repeat, rows)) = block {
        repeat.start = body;
        for cells in rows {
            // Each function is exactly one row.
            let end = place(&mut table, cells, body)?;
            if end != body + 1 {
                return None;
            }
            body = end;
        }
        table.repeat = Some(repeat);
        body = place(&mut table, after, body)?;
    }
    let end = place(&mut table, footer, body)?;
    table.footer = end - body;
    // As in Typst, the last height given repeats.
    let last = heights.last().cloned().unwrap_or_else(|| "auto".to_owned());
    heights.resize(end, last);
    table.heights = heights;
    if let Some((shade, band)) = setting(&table.args, "fill").and_then(fills) {
        (table.shade, table.band) = (shade, band);
        set(&mut table.args, "fill", None);
    }
    table.cells.sort_by_key(|c| (c.row, c.column));
    table.sound().then_some(table)
}

/// Every simple table in the text, outer ones first.
pub(crate) fn all(text: &str) -> Vec<Found> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<Found>) {
        if node.kind() == SyntaxKind::FuncCall
            && text[node.range()].starts_with("table(")
            && let Some(start) = node.offset().checked_sub(1)
            && text.as_bytes()[start] == b'#'
            && let Some(table) = read(node, text)
        {
            out.push(Found {
                range: start..node.range().end,
                table,
            });
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    // Most documents have none, and this runs on every keystroke.
    if text.contains("#table(") {
        let source = Source::detached(text);
        walk(&LinkedNode::new(source.root()), text, &mut out);
    }
    out
}

/// The table that starts at `start`.
fn locate_start(text: &str, start: usize) -> Option<Found> {
    all(text).into_iter().find(|f| f.range.start == start)
}

pub(crate) fn is_table(text: &str, range: &Range<usize>) -> bool {
    all(text).iter().any(|f| f.range == *range)
}

/// Whether a range starts or ends inside a table without staying in one cell,
/// so that changing it would break the table apart.
pub(crate) fn splits(text: &str, from: usize, to: usize) -> bool {
    from < to
        && all(text).iter().any(|found| {
            let table = &found.range;
            let apart = to <= table.start || table.end <= from;
            let around = from <= table.start && table.end <= to;
            let within = found
                .cells()
                .any(|c| c.body.start <= from && to <= c.body.end);
            !(apart || around || within)
        })
}

/// The innermost table with a cell holding `at`, and that cell's number.
fn locate(text: &str, at: usize) -> Option<(Found, usize)> {
    all(text)
        .into_iter()
        .filter_map(|found| {
            let index = found.table.cells.iter().position(|c| {
                c.source
                    .as_ref()
                    .is_some_and(|s| s.start <= at && at <= s.end)
            })?;
            Some((found, index))
        })
        .next_back()
}

/// The block that only sets the table's width, and that width.
fn wrapper(text: &str, table: &Range<usize>) -> Option<(Range<usize>, u32)> {
    component::all(text).into_iter().find_map(|f| {
        let only = f.component.kind == Kind::Box && f.contents.first() == Some(table);
        let percent = f.component.width.as_deref()?.strip_suffix('%')?;
        only.then(|| (f.range, percent.parse().unwrap_or(100)))
    })
}

/// The innermost table with a cell holding `at`, with the box that sets its
/// width if it has one.
pub(crate) fn range_at(text: &str, at: usize) -> Option<Range<usize>> {
    let (found, _) = locate(text, at)?;
    Some(wrapper(text, &found.range).map_or(found.range, |w| w.0))
}

/// Where the caret is, if it is in a table's cell.
pub fn table_at(text: &str, at: usize) -> Option<TableState> {
    let (found, index) = locate(text, at)?;
    let table = &found.table;
    let cell = &table.cells[index];
    let before = &text[cell.source.as_ref()?.start..at];
    let line = before.rsplit('\n').next().unwrap_or_default();
    Some(TableState {
        rows: table.height(),
        columns: table.width(),
        row: cell.row,
        column: cell.column,
        header_rows: table.header,
        footer_rows: table.footer,
        repeat_header: !table.header_args.iter().any(|a| a == NO_REPEAT),
        in_list: ["- ", "+ "]
            .iter()
            .any(|m| line.trim_start().starts_with(m)),
        merged: cell.rows > 1 || cell.columns > 1,
        column_width: table.widths[cell.column].clone(),
        row_height: table.heights[cell.row].clone(),
        percent: wrapper(text, &found.range).map_or(100, |w| w.1),
        band: table.band.clone(),
        fill: setting(&cell.args, "fill").and_then(colour_of),
        align: axis(setting(&cell.args, "align"), &HORIZONTAL).map(str::to_owned),
        vertical: axis(setting(&cell.args, "align"), &VERTICAL).map(str::to_owned),
        padding: setting(&cell.args, "inset").map(str::to_owned),
        repeat: table.repeat.as_ref().map(|r| r.state(cell.row)),
        repeat_footer: !table.footer_args.iter().any(|a| a == NO_REPEAT),
        text_when: cell.colour.clone(),
        fill_when: setting(&cell.args, "fill")
            .and_then(fill_rule)
            .map(|(rule, _)| rule),
        hidden_when: cell.hide.clone(),
        hidden_rows: (0..table.height())
            .filter_map(|row| {
                let when = table.cells.iter().find(|c| c.row == row)?.hide.clone()?;
                Some(HiddenRow { row, when })
            })
            .collect(),
    })
}

fn length(value: &str, column: bool) -> bool {
    let units: &[&str] = if column {
        &["cm", "mm", "in", "pt", "%", "fr"]
    } else {
        &["cm", "mm", "in", "pt", "%"]
    };
    value == "auto" || measure(&Some(value.to_owned()), units, false)
}

fn rounded(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

impl Document {
    /// Inserts or changes a table. Returns what to select.
    pub fn table(&mut self, op: &TableOp) -> Result<(usize, usize), EditError> {
        let eol = self.line_ending();
        let at = match *op {
            TableOp::Insert { at, .. }
            | TableOp::InsertRow { at, .. }
            | TableOp::InsertColumn { at, .. }
            | TableOp::DeleteRow { at }
            | TableOp::DeleteColumn { at }
            | TableOp::Delete { at }
            | TableOp::Header { at, .. }
            | TableOp::Footer { at, .. }
            | TableOp::Repeat { at, .. }
            | TableOp::Move { at, .. }
            | TableOp::Merge { at, .. }
            | TableOp::Split { at }
            | TableOp::Clear { at, .. }
            | TableOp::Size { at, .. }
            | TableOp::Distribute { at, .. }
            | TableOp::AutoFit { at }
            | TableOp::Columns { at, .. }
            | TableOp::Row { at, .. }
            | TableOp::Width { at, .. }
            | TableOp::Style { at, .. }
            | TableOp::Borders { at, .. }
            | TableOp::Band { at, .. }
            | TableOp::Rows { at, .. }
            | TableOp::When { at, .. }
            | TableOp::RepeatFooter { at, .. }
            | TableOp::Unhide { at, .. }
            | TableOp::Format { at, .. }
            | TableOp::Paste { at, .. } => at,
        };
        if self.text().get(at..).is_none() {
            return Err(EditError::InvalidOffset);
        }
        if let TableOp::Insert {
            rows,
            columns,
            header_rows,
            footer_rows,
            percent,
            look,
            ..
        } = *op
        {
            // No tables inside cells yet.
            if table_at(self.text(), at).is_some() {
                return Err(EditError::Protected);
            }
            if let Some(region) = header::region_at(self.text(), at, at) {
                let start = region.start;
                let inner = TableOp::Insert {
                    at: at - start,
                    rows,
                    columns,
                    header_rows,
                    footer_rows,
                    percent,
                    look,
                };
                return self
                    .within(region, at, false, |sub| {
                        let (a, b) = sub.table(&inner)?;
                        Ok(((a, b), b))
                    })
                    .map(|(a, b)| (a + start, b + start));
            }
            if !(1..=200).contains(&rows) || !(1..=20).contains(&columns) {
                return Err(EditError::Protected);
            }
            // Room enough that an empty row can be seen and clicked.
            let mut args = vec!["inset: 7pt".to_owned()];
            match look {
                TableLook::Grid => {}
                TableLook::NoBorders => args.push("stroke: none".to_owned()),
                TableLook::ShadedHeader => {}
            }
            let header = header_rows.min(rows);
            let mut table = Table {
                widths: vec!["1fr".to_owned(); columns],
                heights: vec!["auto".to_owned(); rows],
                args,
                header,
                footer: footer_rows.min(rows - header),
                // Printed once, after the last row.
                footer_args: if footer_rows.min(rows - header) > 0 {
                    vec![NO_REPEAT.to_owned()]
                } else {
                    Vec::new()
                },
                shade: (look == TableLook::ShadedHeader).then(|| "#eeeeee".to_owned()),
                ..Table::default()
            };
            table.fill();
            return self.put_table(&table, at, percent);
        }
        if let TableOp::Paste { clip, .. } = op
            && locate(self.text(), at).is_none()
        {
            if let Some(region) = header::region_at(self.text(), at, at) {
                let start = region.start;
                let inner = TableOp::Paste {
                    at: at - start,
                    to: at - start,
                    clip: clip.clone(),
                };
                return self
                    .within(region, at, false, |sub| {
                        let (a, b) = sub.table(&inner)?;
                        Ok(((a, b), b))
                    })
                    .map(|(a, b)| (a + start, b + start));
            }
            return self.put_table(&clip.table(eol)?, at, 100);
        }
        let (found, index) = locate(self.text(), at).ok_or(EditError::Protected)?;
        let mut table = found.table.clone();
        let (row, column) = (table.cells[index].row, table.cells[index].column);
        // The cell the caret goes to afterwards.
        let mut target = (row, column);
        // The first and last cell pasted, which stay selected.
        let mut pasted = None;
        // The number of the cell at another offset of the same table.
        let other = |at: usize| {
            locate(self.text(), at)
                .filter(|(f, _)| f.range == found.range)
                .map(|(_, i)| i)
                .ok_or(EditError::Protected)
        };
        match op {
            TableOp::Insert { .. } => return Err(EditError::Protected),
            TableOp::Rows {
                list,
                groups,
                empty,
                ..
            } => {
                // The functions are defined at the top of the document.
                if header::region_at(self.text(), found.range.start, found.range.start).is_some() {
                    return Err(EditError::Protected);
                }
                match list {
                    Some(list) => {
                        let detail = table
                            .set_repeat(row, list, groups, empty)
                            .ok_or(EditError::Protected)?;
                        target = (detail, column.min(table.width() - 1));
                    }
                    None => {
                        let repeat = table.repeat.clone().ok_or(EditError::Protected)?;
                        let detail = repeat
                            .parts
                            .iter()
                            .position(|p| *p == repeat::Part::Row)
                            .ok_or(EditError::Protected)?;
                        table.stop_repeating();
                        target = (repeat.start.min(repeat.start + detail), column);
                    }
                }
            }
            TableOp::Move { to, .. } => {
                let cell = &table.cells[index];
                let next = match to {
                    CellMove::Next => Some(index + 1),
                    CellMove::Previous => Some(index.saturating_sub(1)),
                    CellMove::Down => table.covering(cell.row + cell.rows, column).or(Some(index)),
                };
                if let Some(source) = next
                    .and_then(|n| table.cells.get(n))
                    .and_then(|c| c.source.clone())
                {
                    return Ok((source.start, source.end));
                }
                // Tab from the last cell adds a row to the body.
                if next.is_some_and(|n| n >= table.cells.len()) {
                    let end = table.height() - table.footer;
                    let footer = table.footer;
                    table.footer = 0;
                    table.insert_row(end, end.saturating_sub(1));
                    table.header = found.table.header;
                    table.footer = footer;
                    target = (end, 0);
                } else {
                    // A slot the source left empty is written out first.
                    let cell = &table.cells[next.unwrap_or(index)];
                    target = (cell.row, cell.column);
                }
            }
            TableOp::InsertRow { below, .. } => {
                let mut new = if *below {
                    row + table.cells[index].rows
                } else {
                    row
                };
                // A plain row goes above or below the repeating rows.
                if let Some(block) = table.repeat.as_ref().map(|r| r.rows())
                    && block.start < new
                    && new < block.end
                {
                    new = if *below { block.end } else { block.start };
                }
                table.insert_row(new, row);
                target = (new, column);
            }
            TableOp::InsertColumn { right, .. } => {
                if table.width() >= 20 {
                    return Err(EditError::Protected);
                }
                let new = if *right {
                    column + table.cells[index].columns
                } else {
                    column
                };
                table.insert_column(new, column);
                target = (row, new);
            }
            TableOp::DeleteRow { .. } => {
                if table.height() == 1 {
                    return self.delete_table(found.range, at);
                }
                // Without the row that repeats there is nothing to head.
                let repeated = table.repeat.as_ref().is_some_and(|r| {
                    r.rows().contains(&row) && r.parts[row - r.start] == repeat::Part::Row
                });
                if repeated {
                    let start = table.repeat.as_ref().map_or(row, |r| r.start);
                    table.stop_repeating();
                    table.delete_row(start);
                } else {
                    table.delete_row(row);
                }
                if table.height() == 0 {
                    return self.delete_table(found.range, at);
                }
                target = (row.min(table.height() - 1), column);
            }
            TableOp::DeleteColumn { .. } => {
                if table.width() == 1 {
                    return self.delete_table(found.range, at);
                }
                table.delete_column(column);
                target = (row, column.min(table.width() - 1));
            }
            TableOp::Delete { .. } => return self.delete_table(found.range, at),
            TableOp::Header { on, .. } => {
                let mut header = if *on {
                    row + table.cells[index].rows
                } else {
                    row.min(table.header)
                };
                // A merged cell goes into the header whole.
                while let Some(c) = table
                    .cells
                    .iter()
                    .find(|c| c.row < header && c.row + c.rows > header)
                {
                    header = if *on { c.row + c.rows } else { c.row };
                }
                table.header = header;
                table.footer = table.footer.min(table.height() - header);
            }
            TableOp::Unhide { row, .. } => {
                for c in table.cells.iter_mut().filter(|c| c.row == *row) {
                    c.hide = None;
                }
            }
            TableOp::RepeatFooter { on, .. } => {
                table.footer_args.retain(|a| !a.starts_with("repeat:"));
                if !on {
                    table.footer_args.push(NO_REPEAT.to_owned());
                }
            }
            TableOp::When {
                to,
                whole_row,
                when,
                colour,
                fill,
                hide,
                ..
            } => {
                // The functions are defined at the top of the document.
                if header::region_at(self.text(), found.range.start, found.range.start).is_some() {
                    return Err(EditError::Protected);
                }
                let when = when.as_deref().map(str::trim);
                if when.is_some_and(|w| condition::test(w).is_none()) {
                    return Err(EditError::Protected);
                }
                if [colour, fill]
                    .iter()
                    .any(|c| c.as_deref().is_some_and(|c| !is_colour(c)))
                {
                    return Err(EditError::Protected);
                }
                let area = table.area(index, other(*to)?);
                let rows = *whole_row || *hide;
                let rule = |colour: &Option<String>| {
                    Some(Rule {
                        when: when?.to_owned(),
                        colour: colour.clone()?,
                    })
                };
                for c in &mut table.cells {
                    let in_rows = (area.top..area.bottom).contains(&c.row);
                    if !in_rows || !rows && !(area.left..area.right).contains(&c.column) {
                        continue;
                    }
                    if *hide && when.is_some() {
                        c.hide = when.map(str::to_owned);
                        continue;
                    }
                    if when.is_none() {
                        c.hide = None;
                    }
                    c.colour = rule(colour);
                    set_fill_rule(&mut c.args, rule(fill).as_ref()).ok_or(EditError::Protected)?;
                }
            }
            TableOp::Footer { on, .. } => {
                let end = table.height();
                // A new footer is printed once, after the last row.
                if *on && table.footer == 0 {
                    table.footer_args = vec![NO_REPEAT.to_owned()];
                }
                let mut start = if *on {
                    row
                } else {
                    (row + table.cells[index].rows).max(end - table.footer)
                };
                while let Some(c) = table
                    .cells
                    .iter()
                    .find(|c| c.row < start && c.row + c.rows > start)
                {
                    start = if *on { c.row } else { c.row + c.rows };
                }
                table.footer = end - start;
                table.header = table.header.min(start);
            }
            TableOp::Repeat { on, .. } => {
                table.header_args.retain(|a| !a.starts_with("repeat:"));
                if !on {
                    table.header_args.push(NO_REPEAT.to_owned());
                }
            }
            TableOp::Merge { to, .. } => {
                let area = table.area(index, other(*to)?);
                let inside = |c: &Cell| {
                    (area.top..area.bottom).contains(&c.row)
                        && (area.left..area.right).contains(&c.column)
                };
                let text: Vec<&str> = table
                    .cells
                    .iter()
                    .filter(|c| inside(c) && !c.body.trim().is_empty())
                    .map(|c| c.body.as_str())
                    .collect();
                let body = text.join(&eol.repeat(2));
                let args = table
                    .cells
                    .iter()
                    .find(|c| inside(c))
                    .map(|c| c.args.clone())
                    .unwrap_or_default();
                table.cells.retain(|c| !inside(c));
                table.cells.push(Cell {
                    rows: area.bottom - area.top,
                    columns: area.right - area.left,
                    body,
                    args,
                    ..Cell::empty(area.top, area.left)
                });
                table.fill();
                target = (area.top, area.left);
            }
            TableOp::Split { .. } => {
                let cell = &mut table.cells[index];
                let (bottom, right) = (cell.row + cell.rows, cell.column + cell.columns);
                (cell.rows, cell.columns) = (1, 1);
                let args = cell.args.clone();
                table.fill();
                for c in &mut table.cells {
                    if (row..bottom).contains(&c.row) && (column..right).contains(&c.column) {
                        c.args = args.clone();
                    }
                }
            }
            TableOp::Clear { to, .. } => {
                let area = table.area(index, other(*to)?);
                for c in &mut table.cells {
                    if (area.top..area.bottom).contains(&c.row)
                        && (area.left..area.right).contains(&c.column)
                    {
                        c.body.clear();
                    }
                }
            }
            TableOp::Size {
                to, width, height, ..
            } => {
                let area = table.area(index, other(*to)?);
                if let Some(width) = width {
                    if !length(width, true) {
                        return Err(EditError::Protected);
                    }
                    table.widths[area.left..area.right].fill(width.clone());
                }
                if let Some(height) = height {
                    if !length(height, false) {
                        return Err(EditError::Protected);
                    }
                    table.heights[area.top..area.bottom].fill(height.clone());
                }
            }
            TableOp::Distribute { columns, .. } => {
                if *columns {
                    table.widths.fill("1fr".to_owned());
                } else {
                    // Every row takes the tallest height that was set.
                    let points = |h: &String| h.strip_suffix("pt")?.parse::<f64>().ok();
                    let tallest = table.heights.iter().filter_map(points).fold(0.0, f64::max);
                    let height = if tallest > 0.0 {
                        format!("{tallest}pt")
                    } else {
                        "2em".to_owned()
                    };
                    table.heights.fill(height);
                }
            }
            TableOp::AutoFit { .. } => {
                table.widths.fill("auto".to_owned());
                table.heights.fill("auto".to_owned());
            }
            TableOp::Columns { widths, .. } => {
                let total: f64 = widths.iter().sum();
                if widths.len() != table.width() || widths.iter().any(|w| w.is_nan() || *w < 1.0) {
                    return Err(EditError::Protected);
                }
                // Shares rather than lengths, so the table keeps its width.
                let count = widths.len() as f64;
                table.widths = widths
                    .iter()
                    .map(|w| format!("{}fr", rounded(w * count / total)))
                    .collect();
            }
            TableOp::Row {
                row: number,
                height,
                ..
            } => {
                if *number >= table.height() || !(1.0..=2000.0).contains(height) {
                    return Err(EditError::Protected);
                }
                table.heights[*number] = format!("{}pt", rounded(*height));
            }
            TableOp::Width { percent, .. } => {
                return self.table_width(found.range, *percent, at);
            }
            TableOp::Style {
                to,
                fill,
                align,
                vertical,
                padding,
                ..
            } => {
                let area = table.area(index, other(*to)?);
                let fill = match fill.as_deref() {
                    None => None,
                    Some("") => Some(None),
                    Some("none") => Some(Some("none".to_owned())),
                    Some(c) if is_colour(c) => Some(Some(format!("rgb(\"{c}\")"))),
                    Some(_) => return Err(EditError::Protected),
                };
                let allowed = |value: &Option<String>, names: &[&str]| match value.as_deref() {
                    Some(v) if !v.is_empty() && !names.contains(&v) => Err(EditError::Protected),
                    _ => Ok(()),
                };
                allowed(align, &HORIZONTAL)?;
                allowed(vertical, &VERTICAL)?;
                if padding.as_deref().is_some_and(|p| {
                    !p.is_empty() && !measure(&Some(p.to_owned()), &["cm", "mm", "in", "pt"], false)
                }) {
                    return Err(EditError::Protected);
                }
                for c in table.cells.iter_mut().filter(|c| area.holds(c)) {
                    if let Some(fill) = &fill {
                        set(&mut c.args, "fill", fill.clone());
                    }
                    if align.is_some() || vertical.is_some() {
                        let old = setting(&c.args, "align");
                        let pick = |new: &Option<String>, names: &[&str]| match new {
                            Some(v) => (!v.is_empty()).then(|| v.clone()),
                            None => axis(old, names).map(str::to_owned),
                        };
                        let parts: Vec<String> =
                            [pick(align, &HORIZONTAL), pick(vertical, &VERTICAL)]
                                .into_iter()
                                .flatten()
                                .collect();
                        let value = (!parts.is_empty()).then(|| parts.join(" + "));
                        set(&mut c.args, "align", value);
                    }
                    if let Some(padding) = padding {
                        let value = (!padding.is_empty()).then(|| padding.clone());
                        set(&mut c.args, "inset", value);
                    }
                }
            }
            TableOp::Borders { to, edges, .. } => {
                let area = table.area(index, other(*to)?);
                table.set_borders(area, edges).ok_or(EditError::Protected)?;
            }
            TableOp::Band { color, .. } => {
                if color.as_deref().is_some_and(|c| !is_colour(c)) {
                    return Err(EditError::Protected);
                }
                // Another fill would be hidden by this one, so it goes.
                if color.is_some() {
                    set(&mut table.args, "fill", None);
                }
                table.band = color.clone();
            }
            TableOp::Paste { to, clip, .. } => {
                let end = other(*to)?;
                let (first, last) = table.paste(index, end, clip, eol)?;
                pasted = Some((first, last));
                target = last;
            }
            TableOp::Format { to, format, .. } => {
                let end = other(*to)?;
                return self.format_cells(&found, index, end, at, format);
            }
        }
        if !table.sound() {
            return Err(EditError::Protected);
        }
        let written = table.write(eol);
        let new = all(&written)
            .into_iter()
            .next()
            .ok_or(EditError::Protected)?;
        let cell = new
            .table
            .covering(target.0, target.1)
            .and_then(|i| new.table.cells[i].source.clone())
            .ok_or(EditError::Protected)?;
        let start = found.range.start;
        let cursor = start + cell.end;
        // Changes of looks keep the caret and selection where they were.
        if let TableOp::Style { to, .. } | TableOp::Borders { to, .. } | TableOp::When { to, .. } =
            op
        {
            let end = other(*to)?;
            let place = |number: usize, was: usize| {
                let old = &found.table.cells[number];
                let now = new.table.covering(old.row, old.column)?;
                let source = new.table.cells[now].source.as_ref()?;
                let inside = was.saturating_sub(old.source.as_ref().map_or(was, |s| s.start));
                Some(start + source.start + inside.min(source.len()))
            };
            let selected = (place(end, *to), place(index, at));
            let (Some(anchor), Some(cursor)) = selected else {
                return Err(EditError::Protected);
            };
            let steps = self.undo_steps();
            self.splice(found.range.clone(), written, at, cursor)?;
            if let TableOp::When {
                when: Some(_),
                file,
                ..
            } = op
            {
                let before = self.text().len();
                return match self.ensure_data(cursor, file) {
                    Ok(moved) => {
                        self.join_from(steps);
                        // The functions go in above both.
                        let added = self.text().len() - before;
                        Ok((anchor + added, moved))
                    }
                    Err(error) => {
                        self.roll_back(steps);
                        Err(error)
                    }
                };
            }
            return Ok((anchor, cursor));
        }
        if let TableOp::Band { .. } = op {
            let old = found.table.cells[index].source.clone();
            let inside = old.map_or(0, |s| at - s.start);
            let cursor = start + cell.start + inside.min(cell.len());
            self.splice(found.range, written, at, cursor)?;
            return Ok((cursor, cursor));
        }
        let first = pasted.and_then(|(first, _): (clip::Slot, clip::Slot)| {
            let index = new.table.covering(first.0, first.1)?;
            Some(start + new.table.cells[index].source.as_ref()?.end)
        });
        if let TableOp::Rows {
            list: Some(_),
            file,
            ..
        } = op
        {
            // The table and the functions it needs are one undo step.
            let steps = self.undo_steps();
            self.splice(found.range, written, at, cursor)?;
            match self.ensure_data(cursor, file) {
                Ok(cursor) => {
                    self.join_from(steps);
                    return Ok((cursor, cursor));
                }
                Err(error) => {
                    self.roll_back(steps);
                    return Err(error);
                }
            }
        }
        self.splice(found.range, written, at, cursor)?;
        if let Some(first) = first {
            return Ok((first, cursor));
        }
        Ok(match op {
            TableOp::Move { .. } => (start + cell.start, cursor),
            _ => (cursor, cursor),
        })
    }

    /// Writes a new table at `at`, in a paragraph of its own.
    fn put_table(
        &mut self,
        table: &Table,
        at: usize,
        percent: u32,
    ) -> Result<(usize, usize), EditError> {
        let eol = self.line_ending();
        let mut written = table.write(eol);
        if (1..100).contains(&percent) {
            written = format!("#block(width: {percent}%)[{written}]");
        }
        let before = self.text()[..at].trim_end().len();
        let after = self.text().len() - self.text()[at..].trim_start().len();
        let gap = eol.repeat(2);
        if before > 0 {
            written.insert_str(0, &gap);
        }
        written.push_str(&gap);
        let first = all(&written)
            .first()
            .and_then(|f| f.cells().next())
            .map(|c| before + c.body.start)
            .ok_or(EditError::Protected)?;
        self.splice(before..after.max(before), written, at, first)?;
        Ok((first, first))
    }

    /// Formats the text of each cell of an area, as one undo step.
    fn format_cells(
        &mut self,
        found: &Found,
        a: usize,
        b: usize,
        at: usize,
        op: &FormatOp,
    ) -> Result<(usize, usize), EditError> {
        let table = &found.table;
        let area = table.area(a, b);
        let bodies: Vec<Range<usize>> = table
            .cells
            .iter()
            .filter(|c| area.holds(c) && !c.body.trim().is_empty())
            .filter_map(|c| c.source.clone())
            .collect();
        // A switch goes off only when every cell already has it.
        let op = match op {
            FormatOp::Toggle { style } => {
                let all = bodies
                    .iter()
                    .all(|r| styles_of(self.text(), r.start, r.end).contains_key(style));
                FormatOp::Set {
                    style: style.clone(),
                    value: (!all).then(String::new),
                }
            }
            other => other.clone(),
        };
        let steps = self.undo_steps();
        // From the last cell, so that the earlier ones do not move.
        for body in bodies.iter().rev() {
            if let Err(error) = self.format(body.start, body.end, &op) {
                self.roll_back(steps);
                return Err(error);
            }
        }
        self.join_from(steps);
        let ends = locate_start(self.text(), found.range.start).and_then(|new| {
            let end = |number: usize| {
                let old = &table.cells[number];
                let now = new.table.covering(old.row, old.column)?;
                Some(new.table.cells[now].source.as_ref()?.end)
            };
            Some((end(b)?, end(a)?))
        });
        ends.ok_or(EditError::InvalidOffset).or(Ok((at, at)))
    }

    /// Sets how much of the text width the table takes, by a block around it.
    fn table_width(
        &mut self,
        table: Range<usize>,
        percent: u32,
        at: usize,
    ) -> Result<(usize, usize), EditError> {
        if !(1..=100).contains(&percent) {
            return Err(EditError::Protected);
        }
        let source = self.text()[table.clone()].to_owned();
        let range = wrapper(self.text(), &table).map_or_else(|| table.clone(), |w| w.0);
        let (written, shift) = if percent == 100 {
            (source, 0)
        } else {
            let open = format!("#block(width: {percent}%)[");
            (format!("{open}{source}]"), open.len())
        };
        let cursor = (at + range.start + shift).saturating_sub(table.start);
        self.splice(range, written, at, cursor)?;
        Ok((cursor, cursor))
    }

    /// Removes a table, with the block that only set its width.
    fn delete_table(
        &mut self,
        mut range: Range<usize>,
        at: usize,
    ) -> Result<(usize, usize), EditError> {
        if let Some((around, _)) = wrapper(self.text(), &range) {
            range = around;
        }
        // The caption goes with its table.
        if let Some(around) = reference::figure_around(self.text(), &range) {
            range = around.range;
        }
        let text = self.text();
        let before = text[..range.start].trim_end().len();
        let after = text.len() - text[range.end..].trim_start().len();
        let gap = if before > 0 && after < text.len() {
            self.line_ending().repeat(2)
        } else {
            String::new()
        };
        let cursor = before + gap.len();
        self.splice(before..after, gap, at, cursor)?;
        Ok((cursor, cursor))
    }
}
