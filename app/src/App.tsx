import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { caretAt, hit, move, type Direction, type Glyph } from "./caret";

/** Screen pixels per Typst point at 100% zoom. */
const SCALE = 96 / 72;

interface Page {
  width: number;
  height: number;
  hash: string;
  svg: string | null;
  glyphs: Glyph[];
}

interface Diagnostic {
  error: boolean;
  message: string;
  hints: string[];
  line: number | null;
  column: number | null;
}

interface State {
  name: string;
  text: string;
  dirty: boolean;
  cursor: number | null;
}

type Edit =
  | { kind: "insert"; at: number; text: string }
  | { kind: "backspace" | "delete" | "paragraph" | "lineBreak"; at: number };

const arrows: Record<string, Direction> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  Home: "home",
  End: "end",
};

export function App() {
  const [doc, setDoc] = useState<State>({ name: "", text: "", dirty: false, cursor: null });
  const [pages, setPages] = useState<Page[]>([]);
  const [diagnostics, setDiagnostics] = useState<Diagnostic[]>([]);
  const [cursor, setCursor] = useState(0);
  const [view, setView] = useState<"design" | "source">("design");
  const [notice, setNotice] = useState("");
  const [refresh, setRefresh] = useState<number | null>(null);
  const [composing, setComposing] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const cursorRef = useRef(0);
  /** Set when the cursor must move onto editable text after the next layout. */
  const snap = useRef(true);
  const length = useRef(0);
  const pictures = useRef(new Map<string, string>());
  const queue = useRef(Promise.resolve());
  const rendering = useRef(false);
  const stale = useRef<number | null>(null);
  const source = useMemo(() => new TextEncoder().encode(doc.text), [doc.text]);
  const caret = caretAt(pages, source, cursor);

  const place = useCallback((offset: number) => {
    cursorRef.current = offset;
    setCursor(offset);
  }, []);

  /** Renders the latest text. Requests made during a render are merged. */
  const render = useCallback(async (since: number) => {
    stale.current ??= since;
    if (rendering.current) return;
    rendering.current = true;
    while (stale.current !== null) {
      const started = stale.current;
      stale.current = null;
      const output = await invoke<{ pages: Page[] | null; diagnostics: Diagnostic[] }>("render", {
        known: [...pictures.current.keys()],
      });
      setDiagnostics(output.diagnostics);
      if (!output.pages) continue;
      const next = new Map<string, string>();
      const decoded: Promise<unknown>[] = [];
      for (const page of output.pages) {
        let url = pictures.current.get(page.hash) ?? next.get(page.hash);
        if (!url) {
          url = URL.createObjectURL(new Blob([page.svg!], { type: "image/svg+xml" }));
          const image = new Image();
          image.src = url;
          decoded.push(image.decode());
        }
        next.set(page.hash, url);
      }
      await Promise.allSettled(decoded);
      for (const [hash, url] of pictures.current) if (!next.has(hash)) URL.revokeObjectURL(url);
      pictures.current = next;
      setPages(output.pages);
      if (snap.current) {
        snap.current = false;
        const offsets = output.pages.flatMap((p) => p.glyphs.flatMap((g) => [g.start, g.end]));
        const from = cursorRef.current;
        // A document without editable text takes new typing at its end.
        place(
          offsets.length
            ? offsets.reduce((a, b) => (Math.abs(b - from) < Math.abs(a - from) ? b : a))
            : length.current,
        );
      }
      requestAnimationFrame(() => {
        const ms = Math.round(performance.now() - started);
        setRefresh(ms);
        void invoke("report_refresh", { ms, pages: output.pages!.length });
      });
    }
    rendering.current = false;
  }, [place]);

  /** Runs document commands one at a time, so each sees the latest cursor. */
  const run = useCallback(
    (command: () => Promise<State | null>) => {
      const since = performance.now();
      queue.current = queue.current.then(async () => {
        try {
          const state = await command();
          if (!state) return;
          setDoc(state);
          length.current = new TextEncoder().encode(state.text).length;
          setNotice("");
          if (state.cursor !== null) place(state.cursor);
          void render(since);
        } catch (error) {
          setNotice(String(error));
        }
      });
    },
    [place, render],
  );

  const edit = useCallback(
    (make: (at: number) => Edit) => run(() => invoke<State>("apply", { edit: make(cursorRef.current) })),
    [run],
  );

  const file = useCallback(
    (command: "new_document" | "open_document" | "save_document" | "export_pdf" | "current") =>
      run(async () => {
        const state = await invoke<State | null>(command);
        if (state && command !== "save_document") snap.current = true;
        return state;
      }),
    [run],
  );

  useEffect(() => file("current"), [file]);

  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey)) return;
      const key = event.key.toLowerCase();
      const command =
        key === "s" ? () => file("save_document")
        : key === "o" ? () => file("open_document")
        : key === "n" ? () => file("new_document")
        : key === "z" && view === "design" ? () => run(() => invoke<State>(event.shiftKey ? "redo" : "undo"))
        : null;
      if (!command) return;
      event.preventDefault();
      command();
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [file, run, view]);

  useLayoutEffect(() => {
    if (view !== "design") return;
    input.current?.focus({ preventScroll: true });
    input.current?.scrollIntoView({ block: "nearest" });
  }, [view, caret.page, caret.x, caret.y]);

  const commit = () => {
    const text = input.current!.value;
    input.current!.value = "";
    if (text) edit((at) => ({ kind: "insert", at, text }));
  };

  const keyDown = (event: React.KeyboardEvent) => {
    // Keys belong to the input method while it is composing.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (event.metaKey || event.ctrlKey) return;
    if (event.key in arrows) place(move(pages, source, cursorRef.current, arrows[event.key]));
    else if (event.key === "Enter") edit((at) => ({ kind: event.shiftKey ? "lineBreak" : "paragraph", at }));
    else if (event.key === "Backspace") edit((at) => ({ kind: "backspace", at }));
    else if (event.key === "Delete") edit((at) => ({ kind: "delete", at }));
    else return;
    event.preventDefault();
  };

  const click = (event: React.MouseEvent<HTMLDivElement>, index: number) => {
    event.preventDefault();
    const box = event.currentTarget.getBoundingClientRect();
    const offset = hit(pages, index, (event.clientX - box.left) / SCALE, (event.clientY - box.top) / SCALE);
    if (offset !== null) place(offset);
    input.current?.focus({ preventScroll: true });
  };

  const failed = diagnostics.filter((d) => d.error);

  return (
    <div className="shell">
      <header>
        <button onClick={() => file("new_document")}>New</button>
        <button onClick={() => file("open_document")}>Open</button>
        <button onClick={() => file("save_document")}>Save</button>
        <button onClick={() => file("export_pdf")}>Export PDF</button>
        <button onClick={() => run(() => invoke<State>("undo"))}>Undo</button>
        <button onClick={() => run(() => invoke<State>("redo"))}>Redo</button>
        <span className="name">
          {doc.name}
          {doc.dirty ? " *" : ""}
        </span>
      </header>

      {view === "design" ? (
        <main className="design">
          {pages.map((page, index) => (
            <div
              key={index}
              className="page"
              style={{ width: page.width * SCALE, height: page.height * SCALE }}
              onMouseDown={(event) => click(event, index)}
            >
              <img src={pictures.current.get(page.hash)} alt={`Page ${index + 1}`} draggable={false} />
              {index === caret.page && (
                <textarea
                  ref={input}
                  aria-label="Document text"
                  className={composing ? "caret composing" : "caret"}
                  spellCheck={false}
                  autoCorrect="off"
                  autoCapitalize="off"
                  style={{
                    left: caret.x * SCALE,
                    top: (caret.y - caret.size * 0.85) * SCALE,
                    height: caret.size * 1.15 * SCALE,
                    fontSize: caret.size * SCALE,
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
      ) : (
        <main className="source">
          <textarea
            aria-label="Typst source"
            value={doc.text}
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            onChange={(event) => {
              const text = event.target.value;
              setDoc((current) => ({ ...current, text }));
              run(async () => {
                const state = await invoke<State>("set_text", { text });
                // The box already holds this text; replacing it would move the caret.
                setDoc((current) => ({ ...current, dirty: state.dirty }));
                length.current = new TextEncoder().encode(text).length;
                snap.current = true;
                void render(performance.now());
                return null;
              });
            }}
          />
        </main>
      )}

      {(failed.length > 0 || notice) && (
        <aside role="alert">
          {notice && <p>{notice}</p>}
          {failed.map((d, i) => (
            <p key={i}>
              {d.line !== null && `Line ${d.line}, column ${d.column}: `}
              {d.message}
              {d.hints.map((hint) => ` (${hint})`)}
            </p>
          ))}
        </aside>
      )}

      <footer>
        <span>
          Page {pages.length ? caret.page + 1 : 0} of {pages.length}
        </span>
        <span>{refresh === null ? "" : `Refresh ${refresh} ms`}</span>
        <span className="views">
          <button aria-pressed={view === "design"} onClick={() => setView("design")}>
            Design
          </button>
          <button aria-pressed={view === "source"} onClick={() => setView("source")}>
            Source
          </button>
        </span>
      </footer>
    </div>
  );
}
