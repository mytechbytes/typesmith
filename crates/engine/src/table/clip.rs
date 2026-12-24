//! Blocks of cells as they move through the clipboard.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::*;
use crate::fragment::{Block, fragment};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TableClip {
    pub rows: usize,
    pub columns: usize,
    /// Relative column widths, empty when unknown.
    #[serde(default)]
    pub widths: Vec<f64>,
    pub cells: Vec<ClipCell>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClipCell {
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
    #[serde(default)]
    pub blocks: Vec<Block>,
    #[serde(default)]
    pub fill: Option<String>,
    #[serde(default)]
    pub align: Option<String>,
    #[serde(default)]
    pub vertical: Option<String>,
    /// The sides the cell sets itself. No line means the side has none.
    #[serde(default)]
    pub borders: BTreeMap<Edge, Option<Line>>,
}

const EDGES: [Edge; 4] = [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left];

/// The line a side's source draws, if it is written as this module writes it.
fn line(value: &str) -> Option<Option<Line>> {
    if value == "none" {
        return Some(None);
    }
    let colour = |v: &str| colour_of(v.trim()).filter(|c| c != "none");
    let points = |v: &str| v.trim().strip_suffix("pt")?.parse::<f64>().ok();
    if let Some((width, paint)) = value.split_once('+') {
        return Some(Some(Line {
            width: points(width)?,
            color: colour(paint)?,
            style: "solid".to_owned(),
        }));
    }
    let parts = split_top(value.strip_prefix('(')?.strip_suffix(')')?);
    let get = |name| setting_in(&parts, name);
    Some(Some(Line {
        width: points(get("thickness")?)?,
        color: colour(get("paint")?)?,
        style: get("dash")?.trim_matches('"').to_owned(),
    }))
}

fn setting_in<'a>(parts: &[&'a str], name: &str) -> Option<&'a str> {
    parts
        .iter()
        .find_map(|p| p.strip_prefix(name)?.trim_start().strip_prefix(':'))
        .map(str::trim)
}

/// The cells from `at` to `to`, if both are in one table.
pub fn table_copy(text: &str, at: usize, to: usize) -> Option<TableClip> {
    let (found, a) = locate(text, at)?;
    let (other, b) = locate(text, to)?;
    if other.range != found.range {
        return None;
    }
    let table = &found.table;
    let area = table.area(a, b);
    let [_, first, end, _] = table.sections();
    let cells = table
        .cells
        .iter()
        .filter(|c| area.holds(c))
        .map(|c| {
            // A fill from the table travels with the cell.
            let shaded = (c.row == 0).then(|| table.shade.clone()).flatten();
            let banded = ((first..end).contains(&c.row) && (c.row - first) % 2 == 1)
                .then(|| table.band.clone())
                .flatten();
            let align = setting(&c.args, "align");
            ClipCell {
                row: c.row - area.top,
                column: c.column - area.left,
                rows: c.rows,
                columns: c.columns,
                blocks: c
                    .source
                    .as_ref()
                    .map_or_else(Vec::new, |s| fragment(text, s.start, s.end)),
                fill: setting(&c.args, "fill")
                    .and_then(colour_of)
                    .or(banded)
                    .or(shaded)
                    .filter(|f| f != "none"),
                align: axis(align, &HORIZONTAL).map(str::to_owned),
                vertical: axis(align, &VERTICAL).map(str::to_owned),
                borders: EDGES
                    .iter()
                    .zip(sides(setting(&c.args, "stroke")))
                    .filter_map(|(edge, v)| Some((*edge, line(&v?)?)))
                    .collect(),
            }
        })
        .collect();
    let shares: Option<Vec<f64>> = table.widths[area.left..area.right]
        .iter()
        .map(|w| w.strip_suffix("fr")?.parse().ok())
        .collect();
    Some(TableClip {
        rows: area.bottom - area.top,
        columns: area.right - area.left,
        widths: shares.unwrap_or_default(),
        cells,
    })
}

/// Cell text as source.
fn body_of(blocks: &[Block], eol: &str) -> Result<String, EditError> {
    if blocks.is_empty() {
        return Ok(String::new());
    }
    let mut document = Document::new(String::new());
    document.apply(&Edit::Paste {
        from: 0,
        to: 0,
        blocks: blocks.to_vec(),
    })?;
    Ok(document.text().trim().replace('\n', eol))
}

/// Puts a clip's formatting on a cell's settings, leaving what it lacks.
fn style(args: &mut Vec<String>, from: &ClipCell) {
    if let Some(fill) = from.fill.as_deref().filter(|f| is_colour(f)) {
        set(args, "fill", Some(format!("rgb(\"{fill}\")")));
    }
    let align: Vec<&str> = [
        from.align.as_deref().filter(|v| HORIZONTAL.contains(v)),
        from.vertical.as_deref().filter(|v| VERTICAL.contains(v)),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !align.is_empty() {
        set(args, "align", Some(align.join(" + ")));
    }
    for (side, edge) in EDGES.iter().enumerate() {
        if let Some(value) = from.borders.get(edge).and_then(stroke) {
            set_side(args, side, Some(value));
        }
    }
}

impl TableClip {
    /// The cells with their text as source, or an error for a clip that does
    /// not hang together.
    fn read(&self, eol: &str) -> Result<Vec<(Cell, &ClipCell)>, EditError> {
        if !(1..=200).contains(&self.rows) || !(1..=20).contains(&self.columns) {
            return Err(EditError::Protected);
        }
        let mut taken = vec![false; self.rows * self.columns];
        let mut out = Vec::new();
        for from in &self.cells {
            let fits = from.rows >= 1
                && from.columns >= 1
                && from.row.saturating_add(from.rows) <= self.rows
                && from.column.saturating_add(from.columns) <= self.columns;
            if !fits {
                return Err(EditError::Protected);
            }
            for row in from.row..from.row + from.rows {
                for column in from.column..from.column + from.columns {
                    if std::mem::replace(&mut taken[row * self.columns + column], true) {
                        return Err(EditError::Protected);
                    }
                }
            }
            let cell = Cell {
                rows: from.rows,
                columns: from.columns,
                body: body_of(&from.blocks, eol)?,
                ..Cell::empty(from.row, from.column)
            };
            out.push((cell, from));
        }
        Ok(out)
    }

    /// A new table holding the clip.
    pub(super) fn table(&self, eol: &str) -> Result<Table, EditError> {
        let cells = self.read(eol)?;
        let known = self.widths.len() == self.columns
            && self.widths.iter().all(|w| w.is_finite() && *w > 0.0);
        let total: f64 = self.widths.iter().sum();
        let widths = (0..self.columns)
            .map(|i| match known {
                true => format!(
                    "{}fr",
                    rounded(self.widths[i] * self.columns as f64 / total)
                ),
                false => "1fr".to_owned(),
            })
            .collect();
        let mut table = Table {
            widths,
            heights: vec!["auto".to_owned(); self.rows],
            args: vec!["inset: 7pt".to_owned()],
            ..Table::default()
        };
        for (mut cell, from) in cells {
            style(&mut cell.args, from);
            table.cells.push(cell);
        }
        table.fill();
        Ok(table)
    }
}

/// A row and column.
pub(super) type Slot = (usize, usize);

impl Table {
    /// Splits the merged cells that reach into an area.
    fn split_in(&mut self, area: Area) {
        for c in &mut self.cells {
            let touches = c.row < area.bottom
                && c.row + c.rows > area.top
                && c.column < area.right
                && c.column + c.columns > area.left;
            if touches {
                (c.rows, c.columns) = (1, 1);
            }
        }
        self.fill();
    }

    /// Pastes over the cells from `a` to `b`, growing the table to fit.
    /// Returns the first and last slot written.
    pub(super) fn paste(
        &mut self,
        a: usize,
        b: usize,
        clip: &TableClip,
        eol: &str,
    ) -> Result<(Slot, Slot), EditError> {
        let cells = clip.read(eol)?;
        let target = self.area(a, b);
        let (top, left) = (target.top, target.left);
        // One value fills everything selected.
        if clip.rows == 1 && clip.columns == 1 {
            let Some((value, from)) = cells.first() else {
                return Err(EditError::Protected);
            };
            for c in self.cells.iter_mut().filter(|c| target.holds(c)) {
                c.body = value.body.clone();
                style(&mut c.args, from);
            }
            return Ok(((top, left), (target.bottom - 1, target.right - 1)));
        }
        if left + clip.columns > 20 {
            return Err(EditError::Protected);
        }
        while self.width() < left + clip.columns {
            let last = self.width() - 1;
            self.insert_column(last + 1, last);
        }
        // Body rows are added above the footer, so that it is not written over.
        let above_footer = top < self.height() - self.footer;
        loop {
            let limit = self.height() - if above_footer { self.footer } else { 0 };
            if top + clip.rows <= limit {
                break;
            }
            if self.height() >= 2000 {
                return Err(EditError::Protected);
            }
            self.insert_row(limit, limit.saturating_sub(1));
        }
        let area = Area {
            top,
            left,
            bottom: top + clip.rows,
            right: left + clip.columns,
        };
        self.split_in(area);
        let sections = self.sections();
        for (mut cell, from) in cells {
            (cell.row, cell.column) = (cell.row + top, cell.column + left);
            cell.args = self
                .covering(cell.row, cell.column)
                .map(|i| self.cells[i].args.clone())
                .unwrap_or_default();
            style(&mut cell.args, from);
            // A merged cell cannot reach into another section.
            if sections
                .windows(2)
                .all(|s| cell.row < s[0] || cell.row + cell.rows > s[1])
            {
                cell.rows = 1;
            }
            self.cells.retain(|c| {
                !((cell.row..cell.row + cell.rows).contains(&c.row)
                    && (cell.column..cell.column + cell.columns).contains(&c.column))
            });
            self.cells.push(cell);
        }
        self.fill();
        Ok(((top, left), (area.bottom - 1, area.right - 1)))
    }
}
