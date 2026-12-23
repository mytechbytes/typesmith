import { PenLine, Plus } from "lucide-react";
import { useState, type FormEvent } from "react";
import type { FontFamily, StyleInfo, StyleOp, Styles } from "./api";

interface Props {
  styles: StyleInfo[];
  /** The style of the paragraph at the caret. */
  current: string | undefined;
  fonts: FontFamily[];
  disabled: boolean;
  apply: (op: StyleOp) => void;
}

export function StyleControls({ styles, current, fonts, disabled, apply }: Props) {
  const [dialog, setDialog] = useState<"new" | StyleInfo | null>(null);
  const style = styles.find((s) => s.id === current);
  return (
    <>
      <div className="font-controls">
        <div>
          <select
            aria-label="Style"
            title="Paragraph style"
            className="style-list"
            disabled={disabled}
            value={current ?? ""}
            onChange={(e) => apply({ op: "apply", id: e.target.value })}
          >
            {!current && <option value="">Style</option>}
            {styles.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </select>
        </div>
        <div>
          <button
            disabled={disabled || !style?.editable}
            title={style && !style.editable ? "This style was written by hand. Change it in Source view." : "Change this style everywhere"}
            onClick={() => style && setDialog(style)}
          >
            <PenLine size={15} /> Modify
          </button>
          <button disabled={disabled} title="Make a style from the selection" onClick={() => setDialog("new")}>
            <Plus size={15} /> New
          </button>
        </div>
      </div>
      {/* Outside the ribbon rows, so that their layout does not reach it. */}
      {dialog === "new" && (
        <NewStyle
          close={() => setDialog(null)}
          create={(name) => apply({ op: "create", name })}
        />
      )}
      {dialog && dialog !== "new" && (
        <ModifyStyle style={dialog} styles={styles} fonts={fonts} close={() => setDialog(null)} apply={apply} />
      )}
    </>
  );
}

function NewStyle({ create, close }: { create: (name: string) => void; close: () => void }) {
  const [name, setName] = useState("");
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (name.trim()) create(name.trim());
    close();
  };
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog" role="dialog" aria-label="New style" onSubmit={submit}>
        <h2>New style from selection</h2>
        <label>
          Name
          <input autoFocus value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="buttons">
          <button type="button" onClick={close}>
            Cancel
          </button>
          <button type="submit" disabled={!name.trim()}>
            Create
          </button>
        </div>
      </form>
    </div>
  );
}

interface ModifyProps {
  style: StyleInfo;
  styles: StyleInfo[];
  fonts: FontFamily[];
  close: () => void;
  apply: (op: StyleOp) => void;
}

function ModifyStyle({ style, styles, fonts, close, apply }: ModifyProps) {
  const [look, setLook] = useState<Styles>(style.look);
  const [basedOn, setBasedOn] = useState(style.basedOn ?? "");
  const set = (key: string, value: string | null) =>
    setLook(({ [key]: _, ...rest }) => (value === null ? rest : { ...rest, [key]: value }));
  const text = (key: string, label: string) => (
    <label>
      {label}
      <input type="number" min="0" value={look[key] ?? ""} onChange={(e) => set(key, e.target.value || null)} />
      pt
    </label>
  );
  // Normal is the document's text; its paragraphs are set up with the page.
  const normal = style.id === "normal";
  const submit = (event: FormEvent) => {
    event.preventDefault();
    apply({ op: "modify", id: style.id, basedOn: basedOn || null, look });
    close();
  };
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog" role="dialog" aria-label={`Modify ${style.name}`} onSubmit={submit}>
        <h2>Modify {style.name}</h2>
        {!normal && style.level === null && (
          <label>
            Based on
            <select value={basedOn} onChange={(e) => setBasedOn(e.target.value)}>
              <option value="">Nothing</option>
              {styles
                .filter((s) => s.id !== style.id && s.id !== "normal" && s.level === null)
                .map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                  </option>
                ))}
            </select>
          </label>
        )}
        <label>
          Font
          <select value={look.font ?? ""} onChange={(e) => set("font", e.target.value || null)}>
            <option value="">Not set</option>
            {fonts.map((f) => (
              <option key={f.name} value={f.name}>
                {f.name}
              </option>
            ))}
          </select>
        </label>
        {text("size", "Size")}
        <label>
          <input type="checkbox" checked={look.weight === "bold"} onChange={(e) => set("weight", e.target.checked ? "bold" : null)} />
          Bold
        </label>
        <label>
          <input type="checkbox" checked={look.italic !== undefined} onChange={(e) => set("italic", e.target.checked ? "" : null)} />
          Italic
        </label>
        <label>
          <input type="checkbox" checked={look.fill !== undefined} onChange={(e) => set("fill", e.target.checked ? "#000000" : null)} />
          Colour
          <input type="color" disabled={look.fill === undefined} value={look.fill ?? "#000000"} onChange={(e) => set("fill", e.target.value)} />
        </label>
        {!normal && (
          <>
            <label>
              Alignment
              <select value={look.align ?? ""} onChange={(e) => set("align", e.target.value || null)}>
                <option value="">Not set</option>
                <option value="left">Left</option>
                <option value="center">Centre</option>
                <option value="right">Right</option>
              </select>
            </label>
            {text("above", "Space before")}
            {text("below", "Space after")}
          </>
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
