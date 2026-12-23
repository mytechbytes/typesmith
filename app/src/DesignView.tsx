import { useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import type { Edit, Page } from "./api";
import { caretAt, hit, move, type Direction } from "./caret";

/** Screen pixels per Typst point at 100% zoom. */
const SCALE = 96 / 72;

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
  zoom: number;
  /** Set while the pages do not match the text, so clicks cannot be trusted. */
  locked: boolean;
  place: (offset: number) => void;
  edit: (make: (at: number) => Edit) => void;
}

export function DesignView({ pages, pictures, source, cursor, zoom, locked, place, edit }: Props) {
  const [composing, setComposing] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const caret = caretAt(pages, source, cursor);
  const scale = (SCALE * zoom) / 100;

  useLayoutEffect(() => {
    if (locked) return;
    input.current?.focus({ preventScroll: true });
    input.current?.scrollIntoView({ block: "nearest" });
  }, [locked, caret.page, caret.x, caret.y, zoom]);

  const commit = () => {
    const text = input.current!.value;
    input.current!.value = "";
    if (text) edit((at) => ({ kind: "insert", at, text }));
  };

  const keyDown = (event: KeyboardEvent) => {
    // Keys belong to the input method while it is composing.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (event.metaKey || event.ctrlKey) return;
    if (event.key in arrows) place(move(pages, source, cursor, arrows[event.key]));
    else if (event.key === "Enter") edit((at) => ({ kind: event.shiftKey ? "lineBreak" : "paragraph", at }));
    else if (event.key === "Backspace") edit((at) => ({ kind: "backspace", at }));
    else if (event.key === "Delete") edit((at) => ({ kind: "delete", at }));
    else return;
    event.preventDefault();
  };

  const click = (event: MouseEvent<HTMLDivElement>, index: number) => {
    event.preventDefault();
    if (locked) return;
    const box = event.currentTarget.getBoundingClientRect();
    const offset = hit(pages, index, (event.clientX - box.left) / scale, (event.clientY - box.top) / scale);
    if (offset !== null) place(offset);
    input.current?.focus({ preventScroll: true });
  };

  return (
    <main className="design">
      {locked && <p className="notice">The page shows the last version without errors. Fix the errors in Source view to edit here.</p>}
      {pages.map((page, index) => (
        <div
          key={index}
          className="page"
          style={{ width: page.width * scale, height: page.height * scale }}
          onMouseDown={(event) => click(event, index)}
        >
          <img src={pictures.get(page.hash)} alt={`Page ${index + 1}`} draggable={false} />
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
