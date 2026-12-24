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
const page = { width: 200, height: 100, hash: "h", svg: null, glyphs, pictures: [], shapes: [], marks: [], codes: [], cells: [cell(0), cell(1)], section: 0 } as Page;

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
        review={[]}
        activeReview={null}
        openReview={() => {}}
        guides={{ x: [], y: [] }}
        snapper={(_, value) => value}
        grabGuide={() => {}}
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
        copyCells={async () => null}
        pasteMenu={() => {}}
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

describe("cells picked with Esc", () => {
  it("moves between cells with the arrows and goes back to the text with Enter", () => {
    const view = show(11);
    view.press("Escape");
    expect(view.select).toHaveBeenLastCalledWith(null, 12);
    view.press("ArrowRight");
    expect(view.select).toHaveBeenLastCalledWith(null, 22);
    view.press("Delete");
    expect(view.changeTable).toHaveBeenLastCalledWith({ op: "clear" });
    view.press("Enter");
    expect(view.cellKey).not.toHaveBeenCalled();
  });

  it("opens a menu of cell commands on a right click", () => {
    const view = show(11);
    act(() => {
      view.host.querySelector(".page")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 10, clientY: 10 }));
    });
    const items = [...view.host.querySelectorAll<HTMLButtonElement>("[role=menuitem]")];
    expect(items.map((i) => i.textContent)).toContain("Insert row below");
    act(() => items.find((i) => i.textContent === "Insert row below")!.click());
    expect(view.changeTable).toHaveBeenLastCalledWith({ op: "insertRow", below: true });
    expect(view.host.querySelector("[role=menu]")).toBeNull();
  });
});
