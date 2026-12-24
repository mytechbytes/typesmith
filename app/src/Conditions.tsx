import { useState } from "react";
import type { Condition, TableState, Watermark } from "./api";
import { COMPARISONS, comparison } from "./data";
import { Choice, Colour } from "./fields";
import type { TableAction } from "./TableSettings";

/** A condition chosen from lists, or typed as a formula. */
function useCondition(fields: string[]) {
  const [typed, setTyped] = useState(false);
  const [field, setField] = useState("");
  const [how, setHow] = useState("=");
  const [value, setValue] = useState("");
  const [formula, setFormula] = useState("");
  const chosen = fields.includes(field) ? field : (fields[0] ?? "");
  const written = typed || !chosen ? formula.trim() : comparison(chosen, how, value);
  const input = (
    <>
      <div className="buttons">
        <button aria-pressed={!typed} disabled={!chosen} onClick={() => setTyped(false)}>
          Pick
        </button>
        <button aria-pressed={typed || !chosen} onClick={() => setTyped(true)}>
          Formula
        </button>
      </div>
      {typed || !chosen ? (
        <label>
          When
          <input
            aria-label="Condition formula"
            placeholder="amount > 1000 and not paid"
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
            value={formula}
            onChange={(e) => setFormula(e.target.value)}
          />
        </label>
      ) : (
        <>
          <Choice label="When" value={chosen} options={fields.map((f): [string, string] => [f, f])} pick={setField} />
          <Choice label="Comparison" value={how} options={COMPARISONS} pick={setHow} />
          {how !== "empty" && how !== "filled" && (
            <label>
              Value
              <input autoCapitalize="off" autoCorrect="off" spellCheck={false} value={value} onChange={(e) => setValue(e.target.value)} />
            </label>
          )}
        </>
      )}
    </>
  );
  return { written, input };
}

/** Colours and hidden rows that depend on the data. */
export function TableConditions({ table, fields, change }: { table: TableState; fields: string[]; change: (change: TableAction) => void }) {
  const condition = useCondition(fields);
  const [wholeRow, setWholeRow] = useState(true);
  const [colour, setColour] = useState<string | null>("#cc0000");
  const [fill, setFill] = useState<string | null>(null);
  const [hide, setHide] = useState(false);
  const apply = (when: string | null) =>
    change({ op: "when", wholeRow, when, colour: hide ? null : colour, fill: hide ? null : fill, hide, file: "" });
  const styled = table.textWhen ?? table.fillWhen;
  const option = (label: string, value: string | null, set: (value: string | null) => void, initial: string) => (
    <label className="check">
      <input type="checkbox" checked={value !== null} onChange={(e) => set(e.target.checked ? initial : null)} />
      {label}
      {value !== null && <Colour value={value} pick={set} />}
    </label>
  );
  return (
    <>
      <strong>Condition</strong>
      {styled && (
        <>
          <p className="hint">Coloured when {styled.when}</p>
          <div className="buttons">
            <button onClick={() => change({ op: "when", wholeRow: false, when: null, colour: null, fill: null, hide: false, file: "" })}>
              Remove colouring
            </button>
          </div>
        </>
      )}
      {table.hiddenRows.map((hidden) => (
        <div key={hidden.row} className="buttons">
          <p className="hint">
            Row {hidden.row + 1} is left out when {hidden.when}
          </p>
          <button onClick={() => change({ op: "unhide", row: hidden.row })}>Always show</button>
        </div>
      ))}
      {condition.input}
      <label className="check">
        <input type="checkbox" checked={hide} onChange={(e) => setHide(e.target.checked)} />
        Leave the row out
      </label>
      {!hide && (
        <>
          <Choice
            label="Apply to"
            value={wholeRow ? "row" : "cell"}
            options={[["row", "Whole row"], ["cell", "Selected cells"]]}
            pick={(v) => setWholeRow(v === "row")}
          />
          {option("Text colour", colour, setColour, "#cc0000")}
          {option("Fill", fill, setFill, "#fff2cc")}
        </>
      )}
      <div className="buttons">
        <button disabled={!condition.written || (!hide && !colour && !fill)} onClick={() => apply(condition.written)}>
          Apply condition
        </button>
      </div>
    </>
  );
}

interface BlockProps {
  conditions: Condition[];
  fields: string[];
  add: (when: string) => void;
  edit: (at: number, when: string) => void;
  remove: (at: number) => void;
}

/** Paragraphs shown only when a condition holds. */
export function BlockConditions({ conditions, fields, add, edit, remove }: BlockProps) {
  const condition = useCondition(fields);
  return (
    <>
      <strong>Show only when</strong>
      {condition.input}
      <div className="buttons">
        <button disabled={!condition.written} onClick={() => add(condition.written)}>
          Apply to paragraph
        </button>
      </div>
      {conditions.map((found) => (
        <div key={found.from} className="buttons">
          <p className="hint">
            “{found.preview}” when {found.when}
          </p>
          <button disabled={!condition.written} onClick={() => edit(found.from, condition.written)}>
            Change
          </button>
          <button onClick={() => remove(found.from)}>Always show</button>
        </div>
      ))}
    </>
  );
}

/** Large faint text across the back of every page. */
export function WatermarkSettings({ mark, fields, set }: { mark: Watermark | null; fields: string[]; set: (mark: Watermark | null) => void }) {
  const condition = useCondition(fields);
  const [text, setText] = useState<string | null>(null);
  const [only, setOnly] = useState(false);
  const shown = text ?? mark?.text ?? "DRAFT";
  return (
    <>
      <strong>Watermark</strong>
      {mark && <p className="hint">{mark.when ? `“${mark.text}” when ${mark.when}` : `“${mark.text}” on every page`}</p>}
      <label>
        Text
        <input value={shown} onChange={(e) => setText(e.target.value)} />
      </label>
      <label className="check">
        <input type="checkbox" checked={only} onChange={(e) => setOnly(e.target.checked)} />
        Only when
      </label>
      {only && condition.input}
      <div className="buttons">
        <button disabled={!shown.trim() || (only && !condition.written)} onClick={() => set({ text: shown.trim(), when: only ? condition.written : null })}>
          Apply watermark
        </button>
        {mark && <button onClick={() => set(null)}>Remove watermark</button>}
      </div>
    </>
  );
}
