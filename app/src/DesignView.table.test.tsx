// @vitest-environment happy-dom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Page, PlacedCell } from "./api";
import { DesignView } from "./DesignView";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
window.HTMLElement.prototype.scrollIntoView = () => {};

/** One row of two cells, holding "ab" at 10 and "cd" at 20. */
const cell = (column: number): PlacedCell => ({
  x: column * 100,
  y: 0,
  width: 100,
  height: 20,
  from: 10 + column * 10,
  to: 12 + column * 10,
  table: 0,
  row: 0,
  column,
  rows: 1,
  columns: 1,
});
const glyphs = [10, 11, 20, 21].map((start, i) => ({ x: (i < 2 ? 5 : 105) + (i % 2) * 6, y: 14, width: 6, size: 11, start, end: start + 1 }));
const page = { width: 200, height: 100, hash: "h", svg: null, glyphs, pictures: [], shapes: [], marks: [], cells: [cell(0), cell(1)], section: 0 } as Page;

let unmount = () => {};
afterEach(() => unmount());

function show(cursor: number, anchor: number | null = null) {
  const spies = { select: vi.fn(), edit: vi.fn(), cellKey: vi.fn(), changeTable: vi.fn() };
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  unmount = () => {
    act(() => root.unmount());
    host.remove();
  };
  act(() =>
    root.render(
      <DesignView
        pages={[page]}
        pictures={new Map()}
        source={new Uint8Array(40)}
        cursor={cursor}
        anchor={anchor}
        zoom={100}
        locked={false}
        fragment={async () => []}
        level={() => {}}
        symbols={false}
        band={null}
        doubleClick={() => false}
        leave={null}
        picture={undefined}
        resize={() => {}}
        resizeTable={() => {}}
        percent={100}
        {...spies}
      />,
    ),
  );
  const press = (key: string, more: KeyboardEventInit = {}) =>
    act(() => {
      host.querySelector("textarea")!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, ...more }));
    });
  return { ...spies, press, host };
}

describe("keys in a table", () => {
  it("moves between cells with Tab and Enter", () => {
    const view = show(11);
    view.press("Tab");
    view.press("Tab", { shiftKey: true });
    view.press("Enter");
    expect(view.cellKey.mock.calls).toEqual([["next"], ["previous"], ["down"]]);
  });

  it("goes to the next cell past the end of one", () => {
    const view = show(12);
    view.press("ArrowRight");
    expect(view.select).toHaveBeenCalledWith(null, 20);
  });

  it("keeps Home and End inside the cell", () => {
    const view = show(21);
    view.press("Home");
    expect(view.select).toHaveBeenCalledWith(null, 20);
  });

  it("does not delete the edge of a cell", () => {
    const view = show(10);
    view.press("Backspace");
    expect(view.edit).not.toHaveBeenCalled();
  });

  it("empties and marks a selection of cells", () => {
    const view = show(21, 11);
    expect(view.host.querySelectorAll(".selected")).toHaveLength(2);
    view.press("Delete");
    expect(view.changeTable).toHaveBeenCalledWith({ op: "clear" });
    expect(view.edit).not.toHaveBeenCalled();
  });
});
