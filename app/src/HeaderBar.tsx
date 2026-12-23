import { useState } from "react";
import type { Region } from "./api";
import { kindOf } from "./header";

const FORMATS = [
  ["1", "1, 2, 3"],
  ["i", "i, ii, iii"],
  ["I", "I, II, III"],
  ["a", "a, b, c"],
  ["A", "A, B, C"],
];

interface Props {
  region: Region;
  regions: Region[];
  /** The section of the page being edited. */
  section: number;
  link: (on: boolean, first: boolean, even: boolean) => void;
  variants: (first: boolean, even: boolean) => void;
  insert: (count: boolean, format: string) => void;
  remove: () => void;
  close: () => void;
}

export function HeaderBar({ region, regions, section, link, variants, insert, remove, close }: Props) {
  const [format, setFormat] = useState("1");
  const own = regions.filter((r) => r.section === region.section);
  const first = own.some((r) => r.name.endsWith("-first"));
  const even = own.some((r) => r.name.endsWith("-even"));
  const which = region.name.endsWith("-first") ? "First page " : region.name.endsWith("-even") ? "Even page " : even ? "Odd page " : "";
  const kind = kindOf(region);
  return (
    <div className="find-bar header-bar" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <strong>
        {which}
        {which ? kind : kind === "header" ? "Header" : "Footer"}
        {section > 0 && ` — section ${section + 1}`}
      </strong>
      {section > 0 && (
        <label>
          <input type="checkbox" checked={region.section < section} onChange={(e) => link(e.target.checked, first, even)} />
          Same as previous
        </label>
      )}
      <label>
        <input type="checkbox" checked={first} onChange={(e) => variants(e.target.checked, even)} />
        Different first page
      </label>
      <label>
        <input type="checkbox" checked={even} onChange={(e) => variants(first, e.target.checked)} />
        Different odd and even
      </label>
      <select aria-label="Number format" value={format} onChange={(e) => setFormat(e.target.value)}>
        {FORMATS.map(([id, name]) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </select>
      <button onClick={() => insert(false, format)}>Page number</button>
      <button onClick={() => insert(true, format)}>Page count</button>
      {section === 0 && <button onClick={remove}>Remove all</button>}
      <button onClick={close}>Close</button>
    </div>
  );
}
