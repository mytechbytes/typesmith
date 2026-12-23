import {
  AlignCenter, AlignJustify, AlignLeft, AlignRight, IndentDecrease, IndentIncrease, List, ListOrdered, ListRestart,
  Pilcrow, type LucideIcon,
} from "lucide-react";
import type { ParagraphOp, Styles } from "./api";

/** Line spacing as a multiple of Typst's normal 0.65em between lines. */
const spacings = ["1", "1.15", "1.5", "2"];
const leading = (multiple: number) => String(Math.round((0.65 + (multiple - 1) * 1.2) * 100) / 100);
const multiple = (em: string) => String(Math.round(((Number(em) - 0.65) / 1.2 + 1) * 100) / 100);

interface Props {
  styles: Styles;
  disabled: boolean;
  apply: (op: ParagraphOp) => void;
}

export function ParagraphControls({ styles, disabled, apply, symbols, command }: Props & { symbols: boolean; command: (name: string) => void }) {
  const button = (label: string, Icon: LucideIcon, pressed: boolean, run: () => void) => (
    <button disabled={disabled} title={label} aria-label={label} aria-pressed={pressed || undefined} onClick={run}>
      <Icon size={15} />
    </button>
  );
  const align = (side: string, label: string, Icon: LucideIcon) =>
    button(label, Icon, (styles.align ?? "left") === side && !disabled, () =>
      apply({ op: "set", style: "align", value: side }),
    );
  const shown = styles.leading ? multiple(styles.leading) : "";
  return (
    <div className="font-controls">
      <div>
        {button("Bulleted list", List, styles.list === "bullet", () => apply({ op: "list", kind: "bullet" }))}
        {button("Numbered list", ListOrdered, styles.list === "number", () => apply({ op: "list", kind: "number" }))}
        {button("Move list item out (Shift+Tab)", IndentDecrease, false, () => apply({ op: "level", by: -1 }))}
        {button("Move list item in (Tab)", IndentIncrease, false, () => apply({ op: "level", by: 1 }))}
        {button("Restart numbering at 1", ListRestart, false, () => apply({ op: "number", start: 1 }))}
        <button disabled={disabled} title="Continue numbering from the list before" onClick={() => apply({ op: "number", start: null })}>
          Continue
        </button>
      </div>
      <div>
        {align("left", "Align left", AlignLeft)}
        {align("center", "Centre", AlignCenter)}
        {align("right", "Align right", AlignRight)}
        {align("justify", "Justify", AlignJustify)}
        <select
          aria-label="Line spacing"
          title="Line spacing"
          disabled={disabled}
          value={shown}
          onChange={(e) =>
            apply({ op: "set", style: "leading", value: e.target.value ? leading(Number(e.target.value)) : null })
          }
        >
          <option value="">Spacing</option>
          {shown && !spacings.includes(shown) && <option value={shown}>{shown}</option>}
          {spacings.map((s) => (
            <option key={s} value={s}>
              {s}
            </option>
          ))}
        </select>
        <button title="Show formatting symbols" aria-label="Show formatting symbols" aria-pressed={symbols || undefined} onClick={() => command("symbols")}>
          <Pilcrow size={15} />
        </button>
      </div>
    </div>
  );
}

/** Indents, spacing and pagination of the selected paragraphs. */
export function ParagraphLayout({ styles, disabled, apply }: Props) {
  const measure = (style: string, label: string, unit: string) => {
    const commit = (input: HTMLInputElement) => {
      const value = input.value.trim();
      if (value !== (styles[style] ?? "")) apply({ op: "set", style, value: value || null });
    };
    return (
      <label>
        {label}
        <input
          // A new paragraph shows its own value.
          key={styles[style] ?? ""}
          type="number"
          min="0"
          step={unit === "cm" ? "0.25" : "1"}
          disabled={disabled}
          defaultValue={styles[style] ?? ""}
          onBlur={(e) => commit(e.currentTarget)}
          onKeyDown={(e) => e.key === "Enter" && commit(e.currentTarget)}
        />
        {unit}
      </label>
    );
  };
  const check = (style: string, label: string) => (
    <label>
      <input
        type="checkbox"
        disabled={disabled}
        checked={styles[style] !== undefined}
        onChange={(e) => apply({ op: "set", style, value: e.target.checked ? "" : null })}
      />
      {label}
    </label>
  );
  return (
    <div className="paragraph-layout">
      {measure("left", "Left", "cm")}
      {measure("right", "Right", "cm")}
      {measure("first", "First line", "cm")}
      {measure("hanging", "Hanging", "cm")}
      {measure("above", "Before", "pt")}
      {measure("below", "After", "pt")}
      {check("keep", "Keep lines together")}
      {check("next", "Keep with next")}
      {check("break", "Page break before")}
    </div>
  );
}
