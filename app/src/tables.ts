import type { Glyph } from "./caret";
import type { Page, PlacedCell } from "./api";

/** A rectangle of rows and columns, the far edges not included. */
export interface Area {
  top: number;
  left: number;
  bottom: number;
  right: number;
}

/** The innermost cell whose text holds `offset`. */
export function cellOf(pages: Page[], offset: number): PlacedCell | undefined {
  let found: PlacedCell | undefined;
  for (const page of pages) {
    for (const cell of page.cells) {
      if (cell.from <= offset && offset <= cell.to && (!found || cell.to - cell.from < found.to - found.from)) {
        found = cell;
      }
    }
  }
  return found;
}

/** The innermost cell at a point of a page. */
export function cellAt(page: Page, x: number, y: number): PlacedCell | undefined {
  return page.cells
    .filter((c) => x >= c.x && x < c.x + c.width && y >= c.y && y < c.y + c.height)
    .sort((a, b) => a.width * a.height - b.width * b.height)[0];
}

/** The area from one cell to another of its table, taking merged cells whole. */
export function area(pages: Page[], a: PlacedCell, b: PlacedCell): Area {
  const found = {
    top: Math.min(a.row, b.row),
    left: Math.min(a.column, b.column),
    bottom: Math.max(a.row + a.rows, b.row + b.rows),
    right: Math.max(a.column + a.columns, b.column + b.columns),
  };
  const cells = pages.flatMap((p) => p.cells).filter((c) => c.table === a.table);
  for (let grown = true; grown; ) {
    grown = false;
    for (const c of cells) {
      const bottom = c.row + c.rows;
      const right = c.column + c.columns;
      const touches = c.row < found.bottom && bottom > found.top && c.column < found.right && right > found.left;
      const inside = c.row >= found.top && bottom <= found.bottom && c.column >= found.left && right <= found.right;
      if (!touches || inside) continue;
      found.top = Math.min(found.top, c.row);
      found.left = Math.min(found.left, c.column);
      found.bottom = Math.max(found.bottom, bottom);
      found.right = Math.max(found.right, right);
      grown = true;
    }
  }
  return found;
}

export const inArea = (cell: PlacedCell, table: number, a: Area) =>
  cell.table === table && cell.row >= a.top && cell.row < a.bottom && cell.column >= a.left && cell.column < a.right;

/** The cell covering a slot. */
export const cellIn = (pages: Page[], table: number, row: number, column: number) =>
  pages
    .flatMap((p) => p.cells)
    .find(
      (c) => c.table === table && row >= c.row && row < c.row + c.rows && column >= c.column && column < c.column + c.columns,
    );

export type Scope = "row" | "column" | "header" | "body" | "footer" | "table";

/** The first and last cell of a part of the table holding `cell`. */
export function scopeCells(
  pages: Page[],
  cell: PlacedCell,
  scope: Scope,
  sections: { headerRows: number; footerRows: number },
): [PlacedCell, PlacedCell] | null {
  const cells = pages.flatMap((p) => p.cells).filter((c) => c.table === cell.table);
  const rows = Math.max(...cells.map((c) => c.row + c.rows));
  const columns = Math.max(...cells.map((c) => c.column + c.columns));
  const end = rows - sections.footerRows;
  const wanted: Record<Scope, Area> = {
    row: { top: cell.row, left: 0, bottom: cell.row + 1, right: columns },
    column: { top: 0, left: cell.column, bottom: rows, right: cell.column + 1 },
    header: { top: 0, left: 0, bottom: sections.headerRows, right: columns },
    body: { top: sections.headerRows, left: 0, bottom: end, right: columns },
    footer: { top: end, left: 0, bottom: rows, right: columns },
    table: { top: 0, left: 0, bottom: rows, right: columns },
  };
  const { top, left, bottom, right } = wanted[scope];
  if (top >= bottom) return null;
  const first = cellIn(pages, cell.table, top, left);
  const last = cellIn(pages, cell.table, bottom - 1, right - 1);
  return first && last ? [first, last] : null;
}

/** The pages with only one cell's text, for moving the caret inside it. */
export function within(pages: Page[], cell: PlacedCell): Page[] {
  const inside = (g: Glyph) => g.start >= cell.from && g.end <= cell.to;
  return pages.map((p) => ({ ...p, glyphs: p.glyphs.filter(inside) }));
}

/**
 * The column edges of a table on a page, in points, one more than it has
 * columns. `null` where merged cells hide an edge.
 */
export function columnEdges(page: Page, table: number): (number | null)[] {
  const cells = page.cells.filter((c) => c.table === table);
  const count = Math.max(0, ...cells.map((c) => c.column + c.columns));
  return Array.from({ length: count + 1 }, (_, edge) => {
    const starting = cells.find((c) => c.column === edge);
    if (starting) return starting.x;
    const ending = cells.find((c) => c.column + c.columns === edge);
    return ending ? ending.x + ending.width : null;
  });
}

/** The height a row has on the page, given a cell that ends in it. */
export function rowHeight(page: Page, cell: PlacedCell): number {
  const last = cell.row + cell.rows - 1;
  const starts = page.cells.filter((c) => c.table === cell.table && c.row === last).map((c) => c.y);
  return cell.y + cell.height - Math.min(cell.y + (cell.rows === 1 ? 0 : cell.height), ...starts);
}
