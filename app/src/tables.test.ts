import { preset } from "./TableSettings";
import { describe, expect, it } from "vitest";
import type { Page, PlacedCell } from "./api";
import { area, cellAt, cellOf, columnEdges, rowHeight, scopeCells } from "./tables";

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

it("a preset draws some edges and removes others", () => {
  const pen = { width: 1, color: "#000000", style: "solid" as const };
  expect(preset("outer", pen)).toEqual({ top: pen, bottom: pen, left: pen, right: pen, insideH: null, insideV: null });
  expect(Object.keys(preset("dark", pen))).toEqual(["top", "bottom", "left", "right"]);
});

it("finds the ends of a row, column or section", () => {
  const cells = [cell(0, 0), cell(0, 1), cell(1, 0), cell(1, 1)];
  const pages = [{ cells } as Page];
  const sections = { headerRows: 1, footerRows: 0 };
  expect(scopeCells(pages, cells[3], "column", sections)).toEqual([cells[1], cells[3]]);
  expect(scopeCells(pages, cells[3], "header", sections)).toEqual([cells[0], cells[1]]);
  expect(scopeCells(pages, cells[3], "footer", sections)).toBeNull();
});
