import { useState } from "react";
import { settingLabel } from "./settings";
import { EXAMPLES, KINDS, type CodeItem } from "./script";
import { packageRef, withVersion } from "./templates";
import { VersionPicker } from "./VersionPicker";

interface Props {
  items: CodeItem[];
  /** Resolves to false when the code was refused, so it is not lost. */
  change: (at: number, code: string) => Promise<boolean>;
  setField: (at: number, name: string, value: string) => void;
  insert: (code: string) => Promise<boolean>;
  go: (at: number) => void;
  disabled: boolean;
}

function Editor({ source, apply, cancel, action }: {
  source: string;
  apply: (code: string) => void;
  cancel: () => void;
  action: string;
}) {
  const [code, setCode] = useState(source);
  return (
    <>
      <textarea
        aria-label="Code"
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        rows={Math.min(12, Math.max(3, code.split("\n").length + 1))}
        value={code}
        onChange={(e) => setCode(e.target.value)}
      />
      <div className="code-buttons">
        <button onClick={() => apply(code)}>{action}</button>
        <button onClick={cancel}>Cancel</button>
      </div>
    </>
  );
}

/** The document's rules, variables, functions and code, and a way to add more. */
export function CodePanel({ items, change, setField, insert, go, disabled }: Props) {
  const [open, setOpen] = useState<number | null>(null);
  const [adding, setAdding] = useState<number | null>(null);
  return (
    <div className="code-panel" data-keeps-focus>
      <label>
        Insert at the caret
        <select
          aria-label="Insert code"
          value=""
          disabled={disabled}
          onChange={(e) => setAdding(Number(e.target.value))}
        >
          <option value="">Choose…</option>
          {EXAMPLES.map((example, index) => (
            <option key={example.name} value={index}>
              {example.name}
            </option>
          ))}
        </select>
      </label>
      {adding !== null && (
        <Editor
          key={adding}
          source={EXAMPLES[adding].code}
          action="Insert"
          apply={(code) => void insert(code).then((done) => done && setAdding(null))}
          cancel={() => setAdding(null)}
        />
      )}
      {items.length === 0 && <p className="hint">This document has no rules, variables or code.</p>}
      {items.map((item) => (
        <section key={`${item.from} ${item.source}`}>
          <button className="code-title" onClick={() => go(item.from)} title="Show in Source view">
            <small>{KINDS[item.kind]}</small>
            <code>{item.title}</code>
          </button>
          {item.fields.map((field) =>
            field.kind === "bool" ? (
              <label key={field.name}>
                {settingLabel(field.name)}
                <select value={field.value} onChange={(e) => setField(item.from, field.name, e.target.value)}>
                  <option value="true">Yes</option>
                  <option value="false">No</option>
                </select>
              </label>
            ) : (
              <label key={field.name}>
                {settingLabel(field.name)}
                <input
                  key={field.value}
                  type={field.kind === "date" ? "date" : "text"}
                  defaultValue={field.value}
                  onBlur={(e) => e.currentTarget.value !== field.value && setField(item.from, field.name, e.currentTarget.value)}
                  onKeyDown={(e) =>
                    e.key === "Enter" && e.currentTarget.value !== field.value && setField(item.from, field.name, e.currentTarget.value)
                  }
                />
              </label>
            ),
          )}
          {item.kind === "import" && packageRef(item.source) && (
            <VersionPicker
              key={packageRef(item.source)!.name}
              {...packageRef(item.source)!}
              disabled={disabled}
              pick={(version) => void change(item.from, withVersion(item.source, version))}
            />
          )}
          {open === item.from ? (
            <Editor
              source={item.source}
              action="Apply"
              apply={(code) => void change(item.from, code).then((done) => done && setOpen(null))}
              cancel={() => setOpen(null)}
            />
          ) : (
            <div className="code-buttons">
              <button disabled={disabled} onClick={() => setOpen(item.from)}>
                Edit
              </button>
              <button disabled={disabled} onClick={() => void change(item.from, "")}>
                Remove
              </button>
            </div>
          )}
        </section>
      ))}
    </div>
  );
}
