import { useEffect, useState, type ReactNode } from "react";
import type { DataField, DataInfo, DataSetup, Parameter, ParamType } from "./api";
import { lookup, missingValues, parseData, rows, shown } from "./data";

/** A name that only means something within a repeating row. */
const ROW_NAME = /^(index|(item|group|parent)(\.[\w-]+)*)$/;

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
  loadSchema: () => void;
  /** The connection the document reads, shown above the rest. */
  source: ReactNode;
  /** Writes the parameters and settings into the document. */
  setup: (next: DataSetup) => void;
}

export function DataPanel({ info, selected, disabled, insert, change, remove, save, load, reload, loadSchema, source, setup }: Props) {
  const [search, setSearch] = useState("");
  const [draft, setDraft] = useState<string | null>(null);
  const [path, setPath] = useState("");
  useEffect(() => setPath(selected?.path ?? ""), [selected?.from, selected?.path]);
  useEffect(() => setDraft(null), [info?.file, info?.text]);
  const [formula, setFormula] = useState("");
  const [parameters, setParameters] = useState<Parameter[] | null>(null);
  const stored = JSON.stringify(info?.setup?.parameters ?? []);
  useEffect(() => setParameters(null), [info?.file, stored]);
  if (!info) return <p className="empty">No document is open.</p>;

  const { data, error } = parseData(info.text);
  const wanted = search.trim().toLowerCase();
  const list = rows(data).filter(
    (row) => !wanted || row.path.toLowerCase().includes(wanted) || row.value?.toLowerCase().includes(wanted),
  );
  const declared = info.setup?.parameters ?? [];
  const uses = info.fields.flatMap((f) => f.uses);
  const missing = error ? [] : missingValues(data, uses, declared);
  const edited = parameters ?? declared;
  const settings: DataSetup = info.setup ?? { file: info.file ?? "", mark: true, parameters: [] };
  const alter = (index: number, patch: Partial<Parameter>) =>
    setParameters(edited.map((p, i) => (i === index ? { ...p, ...patch } : p)));
  /** A value is a lone path; anything else calculates. */
  const isValue = selected?.uses.length === 1 && selected.uses[0] === selected.path;
  const text = draft ?? info.text ?? "";

  /** Names and data are typed exactly, with no help from the system. */
  const exact = { autoCapitalize: "off", autoCorrect: "off", spellCheck: false };
  return (
    <div className="data">
      {source}
      <p className="empty">{info.file ?? "Save the document to give it data."}</p>
      {selected && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            change(selected.from, path.trim());
          }}
        >
          <label>
            Selected field or formula
            <input {...exact} value={path} disabled={disabled} onChange={(e) => setPath(e.target.value)} />
          </label>
          <p className="empty">
            {isValue
              ? `Shows ${shown(lookup(data, selected.path)) ?? "the default, or nothing: it is not in the data"}`
              : selected.uses.length
                ? `Calculated from ${selected.uses.join(", ")}`
                : ROW_NAME.test(selected.path)
                  ? "Read from the repeating row"
                  : /\b(item|index|group|parent)\b/.test(selected.path)
                    ? "Calculated from the repeating rows"
                    : "Calculated from no data"}
          </p>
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
      {info.problems.length > 0 && (
        <ul role="alert">
          {info.problems.map((problem) => (
            <li key={problem}>{problem}</li>
          ))}
        </ul>
      )}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          insert(formula.trim());
          setFormula("");
        }}
      >
        <label>
          Formula
          <input {...exact} value={formula} disabled={disabled} placeholder="inr(price * quantity)" onChange={(e) => setFormula(e.target.value)} />
        </label>
        <button type="submit" disabled={disabled || !formula.trim()}>
          Insert formula
        </button>
      </form>
      <input {...exact} aria-label="Search fields" placeholder="Search fields" value={search} onChange={(e) => setSearch(e.target.value)} />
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
          {...exact}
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
      <p className="empty">{info.schema ? `Checked against ${info.schema}` : "No JSON Schema."}</p>
      <button onClick={loadSchema}>Load schema…</button>

      <strong>Parameters</strong>
      {edited.map((p, i) => (
        <div className="parameter" key={i}>
          <input {...exact} aria-label="Parameter name" placeholder="name" value={p.name} onChange={(e) => alter(i, { name: e.target.value })} />
          <select aria-label="Parameter type" value={p.kind} onChange={(e) => alter(i, { kind: e.target.value as ParamType })}>
            <option value="text">Text</option>
            <option value="number">Number</option>
            <option value="boolean">Yes/No</option>
            <option value="date">Date</option>
          </select>
          <input
            aria-label="Default value"
            {...exact}
            placeholder={p.kind === "date" ? "2026-12-23" : p.kind === "boolean" ? "true or false" : "default"}
            value={p.default}
            onChange={(e) => alter(i, { default: e.target.value })}
          />
          <button type="button" aria-label="Remove parameter" onClick={() => setParameters(edited.filter((_, at) => at !== i))}>
            ×
          </button>
        </div>
      ))}
      <button type="button" onClick={() => setParameters([...edited, { name: "", kind: "text", default: "" }])}>
        Add parameter
      </button>
      <button disabled={disabled || parameters === null} onClick={() => setup({ ...settings, parameters: edited })}>
        Save parameters
      </button>
      <label className="check">
        <input
          type="checkbox"
          checked={settings.mark}
          disabled={disabled}
          onChange={(e) => setup({ ...settings, mark: e.target.checked })}
        />
        Mark results that counted a missing value with *
      </label>
    </div>
  );
}
