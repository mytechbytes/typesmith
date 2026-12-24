import { Minus, Plus, X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import type { Page } from "./api";
import type { Presentation } from "./views";

interface Props {
  mode: Presentation;
  title: string;
  pages: Page[];
  pictures: Map<string, string>;
  close: () => void;
}

/** The finished pages with nothing to edit: one column to read, or whole pages to look over. */
export function Reader({ mode, title, pages, pictures, close }: Props) {
  const [zoom, setZoom] = useState(100);
  const root = useRef<HTMLDivElement>(null);
  // Keys must not reach the text underneath.
  useEffect(() => root.current?.focus(), []);
  const step = (by: number) => setZoom((z) => Math.min(300, Math.max(50, z + by)));

  return (
    <div
      className={`reader ${mode}`}
      ref={root}
      tabIndex={-1}
      role="dialog"
      aria-label={mode === "reading" ? "Reading view" : "Print preview"}
      onKeyDown={(event) => event.key === "Escape" && close()}
    >
      <header>
        <strong>{mode === "reading" ? "Reading view" : "Print preview"}</strong>
        <span>
          {title} · {pages.length} {pages.length === 1 ? "page" : "pages"}
        </span>
        <span className="end">
          <button aria-label="Smaller" onClick={() => step(-25)}>
            <Minus size={13} />
          </button>
          <button title="Reset size" onClick={() => setZoom(100)}>
            {zoom}%
          </button>
          <button aria-label="Larger" onClick={() => step(25)}>
            <Plus size={13} />
          </button>
          <button onClick={close}>
            <X size={13} /> Close
          </button>
        </span>
      </header>
      <div className="leaves" style={{ "--zoom": zoom / 100 } as CSSProperties}>
        {pages.map((page, index) => (
          <figure key={index}>
            <img
              src={pictures.get(page.hash)}
              alt={`Page ${index + 1}`}
              draggable={false}
              style={{ aspectRatio: `${page.width} / ${page.height}` }}
            />
            {mode === "preview" && <figcaption>{index + 1}</figcaption>}
          </figure>
        ))}
      </div>
    </div>
  );
}
