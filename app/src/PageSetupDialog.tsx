import { useState, type FormEvent } from "react";
import type { PageSetup } from "./api";

const PAPERS = [
  ["a4", "A4"],
  ["a3", "A3"],
  ["a5", "A5"],
  ["us-letter", "US Letter"],
  ["us-legal", "US Legal"],
  ["", "Custom"],
];

type Length = "width" | "height" | "top" | "bottom" | "left" | "right" | "gutter";

interface Props {
  setup: PageSetup;
  section: number;
  apply: (setup: PageSetup) => void;
  close: () => void;
}

export function PageSetupDialog({ setup, section, apply, close }: Props) {
  const [page, setPage] = useState(setup);
  const change = (part: Partial<PageSetup>) => setPage((p) => ({ ...p, ...part }));
  const length = (key: Length, label: string, placeholder: string, min = 0) => (
    <label>
      {label}
      <input
        type="number"
        step="any"
        min={min}
        placeholder={placeholder}
        required={min > 0}
        value={page[key] ?? ""}
        onChange={(e) => change({ [key]: e.target.value === "" ? null : Number(e.target.value) })}
      />
      cm
    </label>
  );
  const submit = (event: FormEvent) => {
    event.preventDefault();
    apply(page);
    close();
  };
  const papers = PAPERS.some(([id]) => id === page.paper) ? PAPERS : [...PAPERS, [page.paper, page.paper]];
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog" role="dialog" aria-label="Page setup" onSubmit={submit}>
        <h2>Page setup{section > 0 && ` — section ${section + 1}`}</h2>
        <label>
          Paper
          <select
            autoFocus
            value={page.paper}
            onChange={(e) =>
              change(e.target.value ? { paper: e.target.value, width: null, height: null } : { paper: "", width: 21, height: 29.7 })
            }
          >
            {papers.map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
        </label>
        {page.paper === "" && (
          <>
            {length("width", "Width", "", 1)}
            {length("height", "Height", "", 1)}
          </>
        )}
        <label>
          Orientation
          <select value={String(page.landscape)} onChange={(e) => change({ landscape: e.target.value === "true" })}>
            <option value="false">Portrait</option>
            <option value="true">Landscape</option>
          </select>
        </label>
        <h3>Margins</h3>
        {length("top", "Top", "Auto")}
        {length("bottom", "Bottom", "Auto")}
        {length("left", "Left", "Auto")}
        {length("right", "Right", "Auto")}
        <h3>Columns</h3>
        <label>
          Number
          <input type="number" min="1" max="6" required value={page.columns} onChange={(e) => change({ columns: Number(e.target.value) })} />
        </label>
        {page.columns > 1 && length("gutter", "Gap", "Auto")}
        <h3>Page colour</h3>
        <label>
          <input
            type="checkbox"
            checked={page.fill !== null}
            onChange={(e) => change({ fill: e.target.checked ? "#fff8e7" : null })}
          />
          Colour the page
          {page.fill !== null && (
            <input type="color" aria-label="Page colour" value={page.fill} onChange={(e) => change({ fill: e.target.value })} />
          )}
        </label>
        {section > 0 && (
          <label>
            <input type="checkbox" checked={page.restart} onChange={(e) => change({ restart: e.target.checked })} />
            Start page numbers at 1
          </label>
        )}
        <div className="buttons">
          <button type="button" onClick={close}>
            Cancel
          </button>
          <button type="submit">Apply</button>
        </div>
      </form>
    </div>
  );
}
