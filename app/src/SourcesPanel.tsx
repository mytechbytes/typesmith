import { useState } from "react";
import { escapeMarkup, plainText } from "./pictures";
import { STYLES, TYPES, describeSource, formFields, type SourceRecord, type SourcesInfo } from "./sources";

interface Props {
  info: SourcesInfo;
  cite: (key: string, supplement: string | null, prose: boolean) => void;
  change: (op: object) => void;
  /** Resolves to false when the source was not saved, so it is not lost. */
  save: (key: string | null, fields: Record<string, string>) => Promise<boolean>;
  remove: (key: string) => void;
  importFile: () => void;
  go: (at: number) => void;
  disabled: boolean;
}

function SourceForm({ record, save, cancel }: {
  record: SourceRecord | null;
  save: (fields: Record<string, string>) => void;
  cancel: () => void;
}) {
  const [fields, setFields] = useState<Record<string, string>>(record?.fields ?? { type: "article" });
  const type = fields.type ?? "misc";
  const known = TYPES.some(([value]) => value === type);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        save(fields);
      }}
    >
      <label>
        Type
        <select value={type} onChange={(e) => setFields({ ...fields, type: e.target.value })}>
          {!known && <option value={type}>{type}</option>}
          {TYPES.map(([value, name]) => (
            <option key={value} value={value}>
              {name}
            </option>
          ))}
        </select>
      </label>
      {formFields(type, record?.fields ?? {}).map(([name, label]) => (
        <label key={name}>
          {label}
          <input
            autoCorrect="off"
            placeholder={name === "author" ? "Family, Given; Family, Given" : undefined}
            value={fields[name] ?? ""}
            onChange={(e) => setFields({ ...fields, [name]: e.target.value })}
          />
        </label>
      ))}
      <div className="code-buttons">
        <button type="submit">Save source</button>
        <button type="button" onClick={cancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}

/** The document's sources, citing them, and the citations made. */
export function SourcesPanel({ info, cite, change, save, remove, importFile, go, disabled }: Props) {
  const [page, setPage] = useState("");
  const [prose, setProse] = useState(false);
  /** The key being edited, or `""` for a new source. */
  const [editing, setEditing] = useState<string | null>(null);
  const submit = (key: string | null) => (fields: Record<string, string>) =>
    void save(key, fields).then((done) => done && setEditing(null));

  return (
    <div className="code-panel" data-keeps-focus>
      {info.problem && <p className="hint">{info.problem}</p>}
      {info.cites.length > 0 && (
        <label>
          Style
          <select
            aria-label="Citation style"
            value={info.style ?? "ieee"}
            onChange={(e) => change({ op: "style", style: e.target.value })}
          >
            {STYLES.map(([value, name]) => (
              <option key={value} value={value}>
                {name}
              </option>
            ))}
          </select>
        </label>
      )}
      <label>
        Page
        <input
          placeholder="Optional, such as p. 4"
          value={page}
          onChange={(e) => setPage(e.target.value)}
        />
      </label>
      <label>
        <input type="checkbox" checked={prose} onChange={(e) => setProse(e.target.checked)} />
        Name the author in the sentence
      </label>
      {info.sources.length === 0 && !info.problem && <p className="hint">No sources yet. Add or import them.</p>}
      {info.sources.map((record) =>
        editing === record.key ? (
          <section key={record.key}>
            <SourceForm record={record} save={submit(record.key)} cancel={() => setEditing(null)} />
          </section>
        ) : (
          <section key={record.key}>
            <span>{describeSource(record)}</span>
            <div className="code-buttons">
              <button
                disabled={disabled}
                onClick={() => {
                  cite(record.key, page ? escapeMarkup(page) : null, prose);
                  setPage("");
                }}
              >
                Cite
              </button>
              <button onClick={() => setEditing(record.key)}>Edit</button>
              <button
                disabled={info.cites.some((c) => c.key === record.key)}
                title="A cited source cannot be removed"
                onClick={() => remove(record.key)}
              >
                Remove
              </button>
            </div>
          </section>
        ),
      )}
      {editing === "" ? (
        <section>
          <SourceForm record={null} save={submit(null)} cancel={() => setEditing(null)} />
        </section>
      ) : (
        <div className="code-buttons">
          <button disabled={disabled} onClick={() => setEditing("")}>
            Add source
          </button>
          <button disabled={disabled} onClick={importFile}>
            Import…
          </button>
        </div>
      )}
      {info.cites.length > 0 && (
        <section>
          <small>Citations</small>
          {info.cites.map((item) => (
            <div key={item.from} className="reference-row">
              <button className="code-title" onClick={() => go(item.from)} title="Show in Source view">
                <code>
                  {item.key}
                  {item.supplement ? ` · ${plainText(item.supplement)}` : ""}
                </code>
              </button>
              <button onClick={() => change({ op: "remove", at: item.from })}>Remove</button>
            </div>
          ))}
        </section>
      )}
    </div>
  );
}
