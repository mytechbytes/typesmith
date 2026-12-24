import { useEffect, useLayoutEffect, useRef, useState, type ClipboardEvent, type KeyboardEvent, type MouseEvent } from "react";
import type { Edit, Page, Placed, PlacedCell, TableOp } from "./api";
import type { TableAction } from "./TableSettings";
import type { Axis, Guides } from "./rulers";
import { area as areaOf, cellAt, cellIn, cellOf, columnEdges, inArea, rowHeight, within } from "./tables";
import { caretAt, hit, move, pastEnd, type Direction } from "./caret";
import { cellsToPaste, clipHtml, clipText, fromHtml, toHtml, toText, type Block, type TableClip } from "./clipboard";
import { dragged, pictureAt, selectable } from "./pictures";
import { boxes, everything, marks, paragraphAt, wordAt, wordMove, type Range } from "./selection";

/** Screen pixels per Typst point at 100% zoom. */
export const SCALE = 96 / 72;

const arrows: Record<string, Direction> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  Home: "home",
  End: "end",
};

export interface ReviewMark {
  key: string;
  kind: "commented" | "inserted" | "deleted" | "misspelt" | "doubtful";
  from: number;
  to: number;
}

interface Props {
  pages: Page[];
  pictures: Map<string, string>;
  source: Uint8Array;
  cursor: number;
  /** The other end of the selection, or null when nothing is selected. */
  anchor: number | null;
  zoom: number;
  /** Set while the pages do not match the text, so clicks cannot be trusted. */
  locked: boolean;
  select: (anchor: number | null, cursor: number) => void;
  edit: (make: (at: number, selected: Range | null) => Edit) => void;
  fragment: (range: Range) => Promise<Block[]>;
  /** Moves list items in or out. */
  level: (by: 1 | -1) => void;
  symbols: boolean;
  /** The space of the header or footer being edited. */
  band: { page: number; top: number; height: number } | null;
  /** Returns whether the click opened or left a header or footer. */
  doubleClick: (page: number, x: number, y: number) => boolean;
  /** Set while a header or footer is being edited. */
  leave: (() => void) | null;
  /** The selected picture or shape. */
  picture: Placed | undefined;
  /** How far a corner of it was dragged, in points, and the page's width. */
  resize: (dx: number, dy: number, max: number) => void;
  /** How much of the text width the caret's table takes. */
  percent: number;
  /** Tab and Enter in a table cell. */
  cellKey: (key: "next" | "previous" | "down") => void;
  changeTable: (change: TableAction) => void;
  /** The cells from one offset to another, for the clipboard. */
  copyCells: (at: number, to: number) => Promise<TableClip | null>;
  /** The Paste command of the right-click menu. */
  pasteMenu: () => void;
  /** Words commented on, added or deleted. A deletion is a spot. */
  review: ReviewMark[];
  activeReview: string | null;
  openReview: (key: string) => void;
  /** Guides placed over every page. */
  guides: Guides;
  /** Where a dragged edge should settle. */
  snapper: (axis: Axis, value: number) => number;
  grabGuide: (axis: Axis, index: number, event: MouseEvent) => void;
  /** A column or row border was dragged. */
  resizeTable: (op: TableOp) => void;
}

export function DesignView({ pages, pictures, source, cursor, anchor, zoom, locked, select, edit, fragment, level, symbols, band, doubleClick, leave, picture, resize, cellKey, changeTable, resizeTable, percent, copyCells, pasteMenu, review, activeReview, openReview, guides, snapper, grabGuide }: Props) {
  /** How far a corner is being dragged, in points. */
  const [sizing, setSizing] = useState<{ dx: number; dy: number } | null>(null);
  const [composing, setComposing] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const dragging = useRef(false);
  /** Content of the current selection, ready before a copy asks for it. */
  const copied = useRef<{ range: Range; blocks: Block[] } | null>(null);
  const copiedCells = useRef<{ key: string; clip: TableClip } | null>(null);
  /** Whole cells are picked with Esc, and arrows move between them. */
  const [picked, setPicked] = useState(false);
  /** Where the right-click menu is open. */
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const caret = caretAt(pages, source, cursor);
  const scale = (SCALE * zoom) / 100;
  const selected =
    anchor === null || anchor === cursor ? null : { from: Math.min(anchor, cursor), to: Math.max(anchor, cursor) };

  const cell = cellOf(pages, cursor);
  const far = anchor === null ? undefined : cellOf(pages, anchor);
  /** The block of cells selected, when the selection leaves a cell. */
  const block = cell && far && far.table === cell.table && far.from !== cell.from ? areaOf(pages, far, cell) : null;
  /** Set while whole cells are selected, one or many. */
  const whole = !!cell && (!!block || picked);
  /** The cells shown as selected. */
  const marked = block ?? (picked && cell ? areaOf(pages, cell, cell) : null);
  /** Both ends of the selected cells, to tell one selection from another. */
  const ends = whole ? `${cursor} ${anchor ?? cursor}` : "";
  /** How far a table border is being dragged, in points. */
  const [shift, setShift] = useState<{ x: number; y: number; dx: number; dy: number } | null>(null);

  // A bar opening or closing above the pages must not move them under the pointer.
  const area = useRef<HTMLElement>(null);
  /** The table's width, as a share of the page's text width. */
  const state = useRef(percent);
  state.current = percent;
  const top = useRef<number | null>(null);
  useLayoutEffect(() => {
    const element = area.current;
    if (!element) return;
    const now = element.getBoundingClientRect().top;
    if (top.current !== null && now !== top.current) element.scrollTop += now - top.current;
    top.current = now;
  });

  useLayoutEffect(() => {
    if (locked) return;
    const field = input.current;
    // Typing in the find bar or a dialog must not be taken away.
    if (window.document.activeElement?.closest("[data-keeps-focus]")) {
      field?.scrollIntoView({ block: "nearest" });
      return;
    }
    field?.focus({ preventScroll: true });
    field?.scrollIntoView({ block: "nearest" });
    if (!field || composing) return;
    // The system only offers Copy and Cut when the field has a selection.
    field.value = selected || picked ? " " : "";
    if (selected || picked) field.select();
    // `source` returns the keyboard here after a ribbon control has changed the text.
  }, [locked, caret.page, caret.x, caret.y, zoom, selected?.from, selected?.to, source, picked]);

  useEffect(() => {
    copiedCells.current = null;
    if (!ends) return;
    let current = true;
    void copyCells(cursor, anchor ?? cursor).then((clip) => {
      if (current && clip) copiedCells.current = { key: ends, clip };
    });
    return () => {
      current = false;
    };
  }, [ends, source, copyCells]);

  useEffect(() => {
    if (!cell) setPicked(false);
  }, [cell]);

  useEffect(() => {
    copied.current = null;
    if (!selected) return;
    let current = true;
    void fragment(selected).then((blocks) => {
      if (current) copied.current = { range: selected, blocks };
    });
    return () => {
      current = false;
    };
  }, [selected?.from, selected?.to, source, fragment]);

  useEffect(() => {
    const release = () => (dragging.current = false);
    window.addEventListener("mouseup", release);
    return () => window.removeEventListener("mouseup", release);
  }, []);

  /** Replaces the selection, or inserts at the caret. */
  const type = (text: string) => {
    // Typing with a picture selected goes after it, not over it.
    if (picture) return edit(() => ({ kind: "insert", at: picture.to, text }));
    // Typing with cells selected goes into the last of them.
    if (block) {
      if (!text) return;
      setPicked(false);
      select(null, cursor);
      return edit((at) => ({ kind: "insert", at, text }));
    }
    // As in a spreadsheet, typing over a picked cell replaces what it holds.
    if (picked && cell) {
      if (!text) return;
      setPicked(false);
      select(null, cell.to);
      if (cell.from === cell.to) return edit((at) => ({ kind: "insert", at, text }));
      return edit(() => ({ kind: "replace", from: cell.from, to: cell.to, text }));
    }
    edit((at, range) => (range ? { kind: "replace", ...range, text } : { kind: "insert", at, text }));
  };

  const commit = () => {
    const text = input.current!.value;
    input.current!.value = "";
    if (text) type(text);
  };

  const goTo = (offset: number, extend: boolean) => select(extend ? (anchor ?? cursor) : null, offset);

  /** The cell beside one, in a direction. */
  const beside = (from: PlacedCell, direction: Direction) =>
    cellIn(
      pages,
      from.table,
      direction === "up" ? from.row - 1 : direction === "down" ? from.row + from.rows : from.row,
      direction === "left" ? from.column - 1 : direction === "right" ? from.column + from.columns : from.column,
    );

  /** Where an arrow key takes the caret, keeping to the cell it is in first. */
  const step = (direction: Direction, extend: boolean) => {
    if (!cell) return move(pages, source, cursor, direction);
    // With cells selected, Shift moves the far corner a cell at a time.
    if (block && extend) return beside(cell, direction)?.to ?? cursor;
    const inside = move(within(pages, cell), source, cursor, direction);
    if (direction === "home" || direction === "end") return inside;
    if (inside !== cursor && inside >= cell.from && inside <= cell.to) return inside;
    const next = beside(cell, direction);
    if (next) return direction === "left" || direction === "up" ? next.to : next.from;
    return move(pages, source, cursor, direction);
  };

  const remove = (kind: "backspace" | "delete", to: (at: number) => number | null) =>
    edit((at, range) => {
      if (range) return { kind: "replace", ...range, text: "" };
      const other = to(at);
      if (other === null || other === at) return { kind, at };
      return { kind: "replace", from: Math.min(at, other), to: Math.max(at, other), text: "" };
    });

  const keyDown = (event: KeyboardEvent) => {
    // Keys belong to the input method while it is composing.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    const { key, shiftKey, altKey, metaKey, ctrlKey } = event;
    // On macOS words go with Option; elsewhere with Control.
    const mac = navigator.platform.startsWith("Mac");
    const word = mac ? altKey : ctrlKey;
    const line = mac && metaKey;

    if (menu && key === "Escape") {
      event.preventDefault();
      return setMenu(null);
    }
    if (cell && picked && !metaKey && !ctrlKey) {
      if (key in arrows && key !== "Home" && key !== "End") {
        event.preventDefault();
        const next = beside(cell, arrows[key]);
        if (next) select(shiftKey ? (anchor ?? cursor) : null, next.to);
        return;
      }
      if (key === "Escape" || key === "F2" || (key === "Enter" && !shiftKey && !altKey)) {
        event.preventDefault();
        setPicked(false);
        return select(null, cell.to);
      }
      if (key === "Enter" && shiftKey) {
        event.preventDefault();
        return select(null, beside(cell, "up")?.to ?? cursor);
      }
    } else if (cell && key === "Escape" && !block) {
      event.preventDefault();
      setPicked(true);
      return select(null, cell.to);
    }

    if (whole && !metaKey && !ctrlKey && (key === "Backspace" || key === "Delete")) {
      event.preventDefault();
      changeTable({ op: "clear" });
      return;
    }
    if (cell && !metaKey && !ctrlKey && (key === "Tab" || (key === "Enter" && !altKey))) {
      // Shift+Enter breaks a line in a cell, and moves up with cells selected.
      if (key === "Tab" || !shiftKey) {
        event.preventDefault();
        cellKey(key === "Tab" ? (shiftKey ? "previous" : "next") : "down");
        return;
      }
      if (block) {
        event.preventDefault();
        select(null, beside(cell, "up")?.to ?? cursor);
        return;
      }
    }

    if (picture && !metaKey && !ctrlKey && ["Backspace", "Delete", "Enter"].includes(key)) {
      event.preventDefault();
      edit(() => ({ kind: key === "Enter" ? "paragraph" : "backspace", at: picture.to }));
      return;
    }

    if (key.toLowerCase() === "v" && shiftKey && (metaKey || ctrlKey)) {
      event.preventDefault();
      void navigator.clipboard.readText().then((text) => text && type(text));
      return;
    }
    if (key in arrows) {
      const direction = arrows[key];
      const sideways = direction === "left" || direction === "right";
      let next: number;
      if (line && !sideways && (direction === "up" || direction === "down")) {
        const all = everything(pages);
        next = all ? (direction === "up" ? all.from : all.to) : cursor;
      } else if (line && sideways) next = move(pages, source, cursor, direction === "left" ? "home" : "end");
      else if (word && sideways) next = wordMove(pages, source, cursor, direction);
      else if (metaKey || ctrlKey) return;
      // An arrow alone leaves the selection at the side it points to.
      else if (selected && !shiftKey && sideways) next = direction === "left" ? selected.from : selected.to;
      else next = step(direction, shiftKey);
      goTo(next, shiftKey);
    } else if (key === "Backspace") {
      // The edge of a cell is not text.
      if (cell && !selected && cursor === cell.from) return event.preventDefault();
      remove("backspace", (at) =>
        line ? move(pages, source, at, "home") : word ? wordMove(pages, source, at, "left") : null,
      );
    } else if (key === "Delete") {
      if (cell && !selected && cursor === cell.to) return event.preventDefault();
      remove("delete", (at) => (word ? wordMove(pages, source, at, "right") : null));
    } else if (metaKey || ctrlKey) {
      return;
    } else if (key === "Tab") {
      level(shiftKey ? -1 : 1);
    } else if (key === "Enter" && (event.metaKey || event.ctrlKey)) {
      edit((at) => ({ kind: "pageBreak", at }));
    } else if (key === "Enter" && cell && altKey) {
      edit((at) => ({ kind: "paragraph", at }));
    } else if (key === "Enter" && shiftKey) {
      if (selected) type("");
      edit((at) => ({ kind: "lineBreak", at }));
    } else if (key === "Enter") {
      edit((at, range) => (range ? { kind: "replace", ...range, text: "\n" } : { kind: "paragraph", at }));
    } else if (key === "Escape" && selected) {
      select(null, cursor);
    } else if (key === "Escape" && leave) {
      leave();
    } else return;
    event.preventDefault();
  };

  const copy = (event: ClipboardEvent) => {
    const ready = copied.current;
    event.preventDefault();
    if (whole) {
      const cells = copiedCells.current;
      if (!cells || cells.key !== ends) return false;
      event.clipboardData.setData("text/plain", clipText(cells.clip));
      event.clipboardData.setData("text/html", clipHtml(cells.clip));
      return true;
    }
    if (!ready || !selected || ready.range.from !== selected.from || ready.range.to !== selected.to) return false;
    event.clipboardData.setData("text/plain", toText(ready.blocks));
    event.clipboardData.setData("text/html", toHtml(ready.blocks));
    return true;
  };

  const paste = (event: ClipboardEvent) => {
    event.preventDefault();
    const html = event.clipboardData.getData("text/html");
    const text = event.clipboardData.getData("text/plain");
    const cells = cellsToPaste(html, text, whole);
    if (cells) return changeTable({ op: "paste", clip: cells });
    const blocks = html ? fromHtml(html) : [];
    if (block) select(null, cursor);
    if (blocks.length) edit((at, range) => ({ kind: "paste", ...(range ?? { from: at, to: at }), blocks }));
    else if (text) type(text);
  };

  /** The offset at a point, taken from the cell there if it is in one. */
  const at = (element: HTMLElement, event: MouseEvent, index: number) => {
    const box = element.getBoundingClientRect();
    const x = (event.clientX - box.left) / scale;
    const y = (event.clientY - box.top) / scale;
    const inside = cellAt(pages[index], x, y);
    return hit(inside ? within(pages, inside) : pages, index, x, y);
  };

  const mouseDown = (event: MouseEvent<HTMLDivElement>, index: number) => {
    event.preventDefault();
    setMenu(null);
    if (locked || event.button !== 0) return;
    setPicked(false);
    if (event.detail === 2) {
      const box = event.currentTarget.getBoundingClientRect();
      if (doubleClick(index, (event.clientX - box.left) / scale, (event.clientY - box.top) / scale)) return;
    }
    const box = event.currentTarget.getBoundingClientRect();
    const found = pictureAt(pages[index], (event.clientX - box.left) / scale, (event.clientY - box.top) / scale);
    input.current?.focus({ preventScroll: true });
    if (found) return select(found.from, found.to);
    const below = pastEnd(pages, source, index, (event.clientY - box.top) / scale);
    const offset = below ?? at(event.currentTarget, event, index);
    if (offset === null) return;
    const inside = cellOf(pages, offset);
    const around = inside ? within(pages, inside) : pages;
    const range =
      event.detail === 2 ? wordAt(around, source, offset) : event.detail >= 3 ? paragraphAt(around, source, offset) : null;
    if (range) select(range.from, range.to);
    else {
      goTo(offset, event.shiftKey);
      dragging.current = true;
    }
  };

  const mouseMove = (event: MouseEvent<HTMLDivElement>, index: number) => {
    if (!dragging.current || locked) return;
    const offset = at(event.currentTarget, event, index);
    if (offset !== null && offset !== cursor) goTo(offset, true);
  };

  const contextMenu = (event: MouseEvent<HTMLDivElement>, index: number) => {
    const box = event.currentTarget.getBoundingClientRect();
    const found = cellAt(pages[index], (event.clientX - box.left) / scale, (event.clientY - box.top) / scale);
    if (locked || !found) return;
    event.preventDefault();
    input.current?.focus({ preventScroll: true });
    // A click inside the selected cells keeps them.
    if (!(marked && inArea(found, cell!.table, marked))) {
      setPicked(true);
      select(null, found.to);
    }
    setMenu({ x: event.clientX, y: event.clientY });
  };

  const menuItems = (): [string, () => void, boolean?][] => {
    // Cut and Copy need the cells picked for the system to offer them.
    const clipboard = (command: "cut" | "copy") => () => void window.document.execCommand(command);
    const merged = !!cell && (cell.rows > 1 || cell.columns > 1);
    return [
      ["Cut", clipboard("cut")],
      ["Copy", clipboard("copy")],
      ["Paste", pasteMenu],
      ["Clear contents", () => changeTable({ op: "clear" })],
      ["Insert row above", () => changeTable({ op: "insertRow", below: false })],
      ["Insert row below", () => changeTable({ op: "insertRow", below: true })],
      ["Insert column left", () => changeTable({ op: "insertColumn", right: false })],
      ["Insert column right", () => changeTable({ op: "insertColumn", right: true })],
      ["Delete row", () => changeTable({ op: "deleteRow" })],
      ["Delete column", () => changeTable({ op: "deleteColumn" })],
      ["Merge cells", () => changeTable({ op: "merge" }), !block],
      ["Split cell", () => changeTable({ op: "split" }), !merged],
    ];
  };

  /** Follows a drag of a table border, and reports it where it is let go. */
  const startShift = (event: MouseEvent, x: number, y: number, done: (dx: number, dy: number) => void) => {
    event.preventDefault();
    event.stopPropagation();
    const { clientX, clientY } = event;
    const moved = (e: globalThis.MouseEvent) => ({
      x,
      y,
      dx: x < 0 ? 0 : snapper("x", x + (e.clientX - clientX) / scale) - x,
      dy: y < 0 ? 0 : snapper("y", y + (e.clientY - clientY) / scale) - y,
    });
    const follow = (e: globalThis.MouseEvent) => setShift(moved(e));
    const finish = (e: globalThis.MouseEvent) => {
      window.removeEventListener("mousemove", follow);
      window.removeEventListener("mouseup", finish);
      setShift(null);
      const { dx, dy } = moved(e);
      if (Math.abs(dx) >= 1 || Math.abs(dy) >= 1) done(dx, dy);
    };
    window.addEventListener("mousemove", follow);
    window.addEventListener("mouseup", finish);
  };

  /** The borders of the caret's table that can be dragged. */
  const borders = (page: Page) => {
    if (!cell) return null;
    const edges = columnEdges(page, cell.table);
    const last = edges.length - 1;
    const complete = edges.every((e): e is number => e !== null);
    return page.cells
      .filter((c) => c.table === cell.table)
      .flatMap((c) => {
        const right = c.column + c.columns;
        const x = c.x + c.width;
        const bottom = c.y + c.height;
        const column = (
          <span
            key={`column ${c.from} ${c.y}`}
            className="border column"
            style={{ left: x * scale, top: c.y * scale, height: c.height * scale }}
            onMouseDown={(event) =>
              startShift(event, x, -1, (dx) => {
                if (!complete) return;
                const widths = edges.slice(1).map((e, i) => (e as number) - (edges[i] as number));
                if (right < last) {
                  const by = Math.max(12 - widths[right - 1], Math.min(widths[right] - 12, dx));
                  widths[right - 1] += by;
                  widths[right] -= by;
                  resizeTable({ op: "columns", at: c.from, widths });
                } else {
                  // The outer edge sets how much of the page the table takes.
                  const width = x - (edges[0] as number);
                  const room = page.width - (edges[0] as number);
                  const percent = Math.round((state.current * Math.min(room, width + dx)) / width);
                  resizeTable({ op: "width", at: c.from, percent: Math.max(10, Math.min(100, percent)) });
                }
              })
            }
          />
        );
        const row = (
          <span
            key={`row ${c.from} ${c.y}`}
            className="border row"
            style={{ left: c.x * scale, top: bottom * scale, width: c.width * scale }}
            onMouseDown={(event) =>
              startShift(event, -1, bottom, (_, dy) => {
                const height = Math.max(8, rowHeight(page, c) + dy);
                resizeTable({ op: "row", at: c.from, row: c.row + c.rows - 1, height });
              })
            }
          />
        );
        return [column, row];
      });
  };

  /** Follows a corner drag, and keeps the size where it is let go. */
  const startResize = (event: MouseEvent, corner: string, box: { x: number; y: number; width: number; height: number }, max: number) => {
    event.preventDefault();
    event.stopPropagation();
    const { clientX, clientY } = event;
    // Dragging away from the middle makes it larger.
    // The edge under the pointer is what settles on a line.
    const east = corner.endsWith("e");
    const south = corner.startsWith("s");
    const right = box.x + (east ? box.width : 0);
    const bottom = box.y + (south ? box.height : 0);
    const moved = (e: globalThis.MouseEvent) => ({
      dx: (snapper("x", right + (e.clientX - clientX) / scale) - right) * (east ? 1 : -1),
      dy: (snapper("y", bottom + (e.clientY - clientY) / scale) - bottom) * (south ? 1 : -1),
    });
    const follow = (e: globalThis.MouseEvent) => setSizing(moved(e));
    const finish = (e: globalThis.MouseEvent) => {
      window.removeEventListener("mousemove", follow);
      window.removeEventListener("mouseup", finish);
      setSizing(null);
      const { dx, dy } = moved(e);
      if (dx || dy) resize(dx, dy, max);
    };
    window.addEventListener("mousemove", follow);
    window.addEventListener("mouseup", finish);
  };

  /** Where a mark shows on a page: its words, or a tick at its spot. */
  const reviewBoxes = (index: number, { from, to }: Range) => {
    if (from < to) return boxes(pages[index], { from, to });
    const spot = caretAt(pages, source, from);
    return spot.page === index ? [{ x: spot.x - 1.5, y: spot.y - spot.size * 0.85, width: 3, height: spot.size * 1.15 }] : [];
  };
  const clicked = (event: MouseEvent, index: number) => {
    const page = event.currentTarget.getBoundingClientRect();
    const x = (event.clientX - page.left) / scale;
    const y = (event.clientY - page.top) / scale;
    const found = review.find((c) =>
      reviewBoxes(index, c).some((b) => x >= b.x && x <= b.x + b.width && y >= b.y && y <= b.y + b.height),
    );
    if (found) openReview(found.key);
  };

  /** The frame around the selection, following a drag. */
  const framed = (found: Placed, max: number) => {
    if (!sizing) return found;
    if ("shape" in found && (found.shape.kind === "rectangle" || found.shape.kind === "ellipse")) {
      return { ...found, width: dragged(found.width, sizing.dx, max), height: dragged(found.height, sizing.dy, max) };
    }
    if ("code" in found && found.code.kind === "code128") {
      return { ...found, width: dragged(found.width, sizing.dx, max), height: dragged(found.height, sizing.dy, max) };
    }
    const width = dragged(found.width, sizing.dx, max);
    return { ...found, width, height: found.width ? (found.height * width) / found.width : found.height };
  };

  return (
    <main className="design" ref={area}>
      {locked && <p className="notice">The page shows the last version without errors. Fix the errors in Source view to edit here.</p>}
      {pages.map((page, index) => (
        <div
          key={index}
          className="page"
          style={{ width: page.width * scale, height: page.height * scale }}
          onMouseDown={(event) => mouseDown(event, index)}
          onClick={(event) => clicked(event, index)}
          onMouseMove={(event) => mouseMove(event, index)}
          onContextMenu={(event) => contextMenu(event, index)}
        >
          <img src={pictures.get(page.hash)} alt={`Page ${index + 1}`} draggable={false} />
          {!locked && band?.page === index && (
            <span className="band" style={{ top: band.top * scale, height: band.height * scale }} />
          )}
          {!locked &&
            picture &&
            selectable(page)
              .filter((p) => p.from === picture.from)
              .map((found) => {
                const box = framed(found, page.width);
                return (
                  <span
                    key={found.from}
                    className="picture-frame"
                    style={{
                      left: box.x * scale,
                      top: box.y * scale,
                      width: box.width * scale,
                      height: box.height * scale,
                    }}
                  >
                    {/* A divider fills its width; it has a length in the inspector. */}
                    {!("mark" in found) && !("shape" in found && found.shape.kind === "divider") &&
                      (["nw", "ne", "sw", "se"] as const).map((corner) => (
                        <span
                          key={corner}
                          className={`handle ${corner}`}
                          onMouseDown={(event) => startResize(event, corner, found, page.width)}
                        />
                      ))}
                  </span>
                );
              })}
          {!locked &&
            marked &&
            page.cells
              .filter((c) => inArea(c, cell!.table, marked))
              .map((c) => (
                <span
                  key={`cell ${c.from} ${c.y}`}
                  className="selected"
                  style={{ left: c.x * scale, top: c.y * scale, width: c.width * scale, height: c.height * scale }}
                />
              ))}
          {!locked && borders(page)}
          {(["x", "y"] as const).flatMap((axis) =>
            guides[axis].map((at, i) => (
              <span
                key={`${axis} ${i}`}
                className={`placed ${axis}`}
                title="Drag to move. Drag off the page to remove."
                style={axis === "x" ? { left: at * scale } : { top: at * scale }}
                onMouseDown={(event) => grabGuide(axis, i, event)}
                onClick={(event) => event.stopPropagation()}
              />
            )),
          )}
          {shift && page.cells.some((c) => c.table === cell?.table) && (
            <span
              className={shift.x < 0 ? "guide row" : "guide column"}
              style={shift.x < 0 ? { top: (shift.y + shift.dy) * scale } : { left: (shift.x + shift.dx) * scale }}
            />
          )}
          {!locked &&
            review.flatMap((c) =>
              reviewBoxes(index, c).map((box) => (
                <span
                  key={`${c.key} ${box.x}:${box.y}`}
                  className={`${c.kind}${c.key === activeReview ? " active" : ""}`}
                  style={{ left: box.x * scale, top: box.y * scale, width: box.width * scale, height: box.height * scale }}
                />
              )),
            )}
          {!locked &&
            selected &&
            !marked &&
            !picture &&
            boxes(page, selected).map((box) => (
              <span
                key={`${box.x}:${box.y}`}
                className="selected"
                style={{ left: box.x * scale, top: box.y * scale, width: box.width * scale, height: box.height * scale }}
              />
            ))}
          {!locked &&
            symbols &&
            marks(page, source).map((mark) => (
              <span
                key={`${mark.x}:${mark.y}`}
                className="symbol"
                style={{ left: mark.x * scale, top: (mark.y - mark.size * 0.85) * scale, fontSize: mark.size * scale }}
              >
                {mark.text}
              </span>
            ))}
          {!locked && index === caret.page && (
            <textarea
              ref={input}
              aria-label="Document text"
              className={picture ? "caret away" : composing ? "caret composing" : "caret"}
              spellCheck={false}
              autoCorrect="off"
              autoCapitalize="off"
              style={{
                left: caret.x * scale,
                top: (caret.y - caret.size * 0.85) * scale,
                height: caret.size * 1.15 * scale,
                fontSize: caret.size * scale,
              }}
              onKeyDown={keyDown}
              onCopy={copy}
              onCut={(event) => {
                if (copy(event)) type("");
              }}
              onPaste={paste}
              onInput={(event) => {
                if (!(event.nativeEvent as InputEvent).isComposing && !composing) commit();
              }}
              onCompositionStart={() => setComposing(true)}
              onCompositionEnd={() => {
                setComposing(false);
                commit();
              }}
            />
          )}
        </div>
      ))}
      {menu && cell && (
        <ul
          className="context-menu"
          role="menu"
          aria-label="Table cell"
          style={{ left: menu.x, top: menu.y }}
          // The keyboard stays on the page, so that Cut and Copy reach it.
          onMouseDown={(event) => event.preventDefault()}
        >
          {menuItems().map(([label, run, disabled]) => (
            <li key={label} role="none">
              <button
                role="menuitem"
                disabled={disabled}
                onClick={() => {
                  setMenu(null);
                  run();
                }}
              >
                {label}
              </button>
            </li>
          ))}
        </ul>
      )}
    </main>
  );
}
