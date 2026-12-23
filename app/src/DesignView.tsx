import { useEffect, useLayoutEffect, useRef, useState, type ClipboardEvent, type KeyboardEvent, type MouseEvent } from "react";
import type { Edit, Page } from "./api";
import { caretAt, hit, move, type Direction } from "./caret";
import { fromHtml, toHtml, toText, type Block } from "./clipboard";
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
}

export function DesignView({ pages, pictures, source, cursor, anchor, zoom, locked, select, edit, fragment, level, symbols, band, doubleClick, leave }: Props) {
  const [composing, setComposing] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const dragging = useRef(false);
  /** Content of the current selection, ready before a copy asks for it. */
  const copied = useRef<{ range: Range; blocks: Block[] } | null>(null);
  const caret = caretAt(pages, source, cursor);
  const scale = (SCALE * zoom) / 100;
  const selected =
    anchor === null || anchor === cursor ? null : { from: Math.min(anchor, cursor), to: Math.max(anchor, cursor) };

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
    field.value = selected ? " " : "";
    if (selected) field.select();
    // `source` returns the keyboard here after a ribbon control has changed the text.
  }, [locked, caret.page, caret.x, caret.y, zoom, selected?.from, selected?.to, source]);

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
  const type = (text: string) =>
    edit((at, range) => (range ? { kind: "replace", ...range, text } : { kind: "insert", at, text }));

  const commit = () => {
    const text = input.current!.value;
    input.current!.value = "";
    if (text) type(text);
  };

  const goTo = (offset: number, extend: boolean) => select(extend ? (anchor ?? cursor) : null, offset);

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
      else next = move(pages, source, cursor, direction);
      goTo(next, shiftKey);
    } else if (key === "Backspace") {
      remove("backspace", (at) =>
        line ? move(pages, source, at, "home") : word ? wordMove(pages, source, at, "left") : null,
      );
    } else if (key === "Delete") {
      remove("delete", (at) => (word ? wordMove(pages, source, at, "right") : null));
    } else if (metaKey || ctrlKey) {
      return;
    } else if (key === "Tab") {
      level(shiftKey ? -1 : 1);
    } else if (key === "Enter" && (event.metaKey || event.ctrlKey)) {
      edit((at) => ({ kind: "pageBreak", at }));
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
    if (!ready || !selected || ready.range.from !== selected.from || ready.range.to !== selected.to) return false;
    event.clipboardData.setData("text/plain", toText(ready.blocks));
    event.clipboardData.setData("text/html", toHtml(ready.blocks));
    return true;
  };

  const paste = (event: ClipboardEvent) => {
    event.preventDefault();
    const html = event.clipboardData.getData("text/html");
    const blocks = html ? fromHtml(html) : [];
    const text = event.clipboardData.getData("text/plain");
    if (blocks.length) edit((at, range) => ({ kind: "paste", ...(range ?? { from: at, to: at }), blocks }));
    else if (text) type(text);
  };

  const at = (element: HTMLElement, event: MouseEvent, index: number) => {
    const box = element.getBoundingClientRect();
    return hit(pages, index, (event.clientX - box.left) / scale, (event.clientY - box.top) / scale);
  };

  const mouseDown = (event: MouseEvent<HTMLDivElement>, index: number) => {
    event.preventDefault();
    if (locked || event.button !== 0) return;
    if (event.detail === 2) {
      const box = event.currentTarget.getBoundingClientRect();
      if (doubleClick(index, (event.clientX - box.left) / scale, (event.clientY - box.top) / scale)) return;
    }
    const offset = at(event.currentTarget, event, index);
    input.current?.focus({ preventScroll: true });
    if (offset === null) return;
    const range =
      event.detail === 2 ? wordAt(pages, source, offset) : event.detail >= 3 ? paragraphAt(pages, source, offset) : null;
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

  return (
    <main className="design">
      {locked && <p className="notice">The page shows the last version without errors. Fix the errors in Source view to edit here.</p>}
      {pages.map((page, index) => (
        <div
          key={index}
          className="page"
          style={{ width: page.width * scale, height: page.height * scale }}
          onMouseDown={(event) => mouseDown(event, index)}
          onMouseMove={(event) => mouseMove(event, index)}
        >
          <img src={pictures.get(page.hash)} alt={`Page ${index + 1}`} draggable={false} />
          {!locked && band?.page === index && (
            <span className="band" style={{ top: band.top * scale, height: band.height * scale }} />
          )}
          {!locked &&
            selected &&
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
              className={composing ? "caret composing" : "caret"}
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
    </main>
  );
}
