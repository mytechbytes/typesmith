import { describe, expect, it } from "vitest";
import type { Page, PlacedCell } from "./api";
import { area, cellAt, cellOf, columnEdges, rowHeight } from "./tables";

const cell = (row: number, column: number, rows = 1, columns = 1): PlacedCell => ({
  x: column * 100,
  y: row * 20,
  width: columns * 100,
  height: rows * 20,
  from: row * 100 + column * 10,
  to: row * 100 + column * 10 + 5,
  table: 0,
  row,
  column,
  rows,
  columns,
});

const page = (cells: PlacedCell[]) => ({ cells }) as unknown as Page;

describe("tables", () => {
  // Three rows and columns, with a merged cell in the middle of the top two.
  const merged = cell(0, 1, 2, 2);
  const cells = [cell(0, 0), merged, cell(1, 0), cell(2, 0), cell(2, 1), cell(2, 2)];
  const pages = [page(cells)];

  it("finds cells by offset and by point", () => {
    expect(cellOf(pages, 103)).toBe(cells[2]);
    expect(cellAt(pages[0], 250, 30)).toBe(merged);
  });

  it("grows a selection until no merged cell is cut", () => {
    expect(area(pages, cells[2], cells[4])).toEqual({ top: 0, left: 0, bottom: 3, right: 3 });
    expect(area(pages, cells[0], cells[2])).toEqual({ top: 0, left: 0, bottom: 2, right: 1 });
  });

  it("measures columns and rows for resizing", () => {
    expect(columnEdges(pages[0], 0)).toEqual([0, 100, 200, 300]);
    expect(rowHeight(pages[0], cells[0])).toBe(20);
    expect(rowHeight(pages[0], merged)).toBe(20);
  });
});
