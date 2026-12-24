import { useEffect, useState } from "react";
import type { DataField, DataInfo } from "./api";
import { lookup, parseData, rows, shown } from "./data";

interface Props {
  info: DataInfo | null;
  /** The field the caret is on. */
  selected: DataField | null;
  disabled: boolean;
  insert: (path: string) => void;
  change: (at: number, path: string) => void;
  remove: (at: number) => void;
  save: (text: string) => void;
  load: () => void;
  reload: () => void;
}

export function DataPanel({ info, selected, disabled, insert, change, remove, save, load, reload }: Props) {
  const [search, setSearch] = useState("");
  const [draft, setDraft] = useState<string | null>(null);
  const [path, setPath] = useState("");
  useEffect(() => setPath(selected?.path ?? ""), [selected?.from, selected?.path]);
  useEffect(() => setDraft(null), [info?.file, info?.text]);
  if (!info) return <p className="empty">No document is open.</p>;

  const { data, error } = parseData(info.text);
  const wanted = search.trim().toLowerCase();
  const list = rows(data).filter(
    (row) => !wanted || row.path.toLowerCase().includes(wanted) || row.value?.toLowerCase().includes(wanted),
  );
  const missing = error ? [] : [...new Set(info.fields.map((f) => f.path).filter((p) => shown(lookup(data, p)) === null))];
  const text = draft ?? info.text ?? "";

  return (
    <div className="data">
      <p className="empty">{info.file ?? "Save the document to give it data."}</p>
      {selected && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            change(selected.from, path.trim());
          }}
        >
          <label>
            Selected field
            <input value={path} disabled={disabled} onChange={(e) => setPath(e.target.value)} />
          </label>
          <p className="empty">Shows {shown(lookup(data, selected.path)) ?? "nothing: it is not in the data"}</p>
          <button type="submit" disabled={disabled || !path.trim() || path.trim() === selected.path}>
            Change
          </button>
          <button type="button" disabled={disabled} onClick={() => remove(selected.from)}>
            Remove
          </button>
        </form>
      )}
      {error && <p role="alert">The data file is not valid JSON. {error}</p>}
      {missing.length > 0 && <p role="alert">Missing from the data: {missing.join(", ")}</p>}
      <input aria-label="Search fields" placeholder="Search fields" value={search} onChange={(e) => setSearch(e.target.value)} />
      <ul className="outline">
        {list.map((row) => (
          <li key={row.path}>
            {row.value === null ? (
              <span style={{ paddingLeft: 8 + row.depth * 12 }}>{row.name}</span>
            ) : (
              <button
                style={{ paddingLeft: 8 + row.depth * 12 }}
                disabled={disabled}
                title={`Insert {{${row.path}}}`}
                onClick={() => insert(row.path)}
              >
                {row.name} <em>{row.value}</em>
              </button>
            )}
          </li>
        ))}
      </ul>
      <label>
        Sample data (JSON)
        <textarea
          rows={8}
          spellCheck={false}
          disabled={!info.file}
          placeholder={'{ "customer": { "name": "…" } }'}
          value={text}
          onChange={(e) => setDraft(e.target.value)}
        />
      </label>
      <button disabled={draft === null || !info.file} onClick={() => draft !== null && save(draft)}>
        Save data
      </button>
      <button onClick={load}>Load JSON file…</button>
      <button disabled={!info.file} onClick={reload}>
        Reload
      </button>
    </div>
  );
}
