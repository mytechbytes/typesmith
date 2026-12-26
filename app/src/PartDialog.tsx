import { useState, type FormEvent } from "react";
import type { DataList } from "./data";
import { Choice } from "./fields";
import { chartCode, keysOf, subreportCode, type ChartKind } from "./parts";

interface Props {
  part: "chart" | "subreport";
  /** The lists in the document's data. */
  lists: DataList[];
  insert: (code: string) => void;
  close: () => void;
}

const options = (values: string[]) => values.map((v): [string, string] => [v, v]);

/** A chart or a subreport over the lists of the document's data. */
export function PartDialog({ part, lists, insert, close }: Props) {
  const paths = lists.map((l) => l.path);
  const [list, setList] = useState(paths[0] ?? "");
  const [child, setChild] = useState(paths[1] ?? paths[0] ?? "");
  const [kind, setKind] = useState<ChartKind>("bar-chart");
  const [title, setTitle] = useState("");
  const [picked, setPicked] = useState<Record<string, string>>({});
  const parentKeys = keysOf(lists, list);
  const childKeys = keysOf(lists, child);
  const chosen = (name: string, keys: string[], usual = 0) =>
    keys.includes(picked[name]) ? picked[name] : (keys[usual] ?? keys[0] ?? "");
  const pick = (name: string) => (value: string) => setPicked({ ...picked, [name]: value });

  const label = chosen("label", parentKeys);
  // A chart draws numbers, so the first column of them is offered.
  const numbers = lists.find((l) => l.path === list)?.numbers ?? [];
  const counted = parentKeys.findIndex((k) => k !== label && numbers.includes(k));
  const value = chosen("value", parentKeys, counted < 0 ? 1 : counted);
  const key = chosen("key", parentKeys);
  const match = chosen("match", childKeys);
  const heading = chosen("heading", parentKeys, 1);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    insert(
      part === "chart"
        ? chartCode({ kind, list, label, value, title })
        : subreportCode({ parents: list, lines: child, key, match, heading, columns: childKeys.filter((k) => k !== match) }),
    );
    close();
  };
  const name = part === "chart" ? "Insert chart" : "Insert subreport";
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog" role="dialog" aria-label={name} onSubmit={submit}>
        <h2>{name}</h2>
        {paths.length === 0 ? (
          <p className="hint">
            The data has no lists yet. Add one in the Data panel, or preview a query of a saved connection.
          </p>
        ) : part === "chart" ? (
          <>
            <Choice label="Type" value={kind} options={[["bar-chart", "Bar"], ["line-chart", "Line"], ["pie-chart", "Pie"]]} pick={(k) => setKind(k as ChartKind)} />
            <Choice label="Rows from" value={list} options={options(paths)} pick={setList} />
            <Choice label="Labels" value={label} options={options(parentKeys)} pick={pick("label")} />
            <Choice label="Values" value={value} options={options(parentKeys)} pick={pick("value")} />
            <label>
              Title
              <input value={title} onChange={(e) => setTitle(e.target.value)} />
            </label>
          </>
        ) : (
          <>
            <Choice label="A block for each of" value={list} options={options(paths)} pick={setList} />
            <Choice label="Heading" value={heading} options={options(parentKeys)} pick={pick("heading")} />
            <Choice label="Lines from" value={child} options={options(paths)} pick={setChild} />
            <Choice label="Line column" value={match} options={options(childKeys)} pick={pick("match")} />
            <Choice label="equals" value={key} options={options(parentKeys)} pick={pick("key")} />
          </>
        )}
        <div className="buttons">
          <button type="button" onClick={close}>
            Cancel
          </button>
          <button type="submit" disabled={paths.length === 0}>
            Insert
          </button>
        </div>
      </form>
    </div>
  );
}
