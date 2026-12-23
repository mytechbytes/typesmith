import {
  AArrowDown, AArrowUp, Bold, Highlighter, Italic, RemoveFormatting, Strikethrough, Subscript, Superscript, Underline,
} from "lucide-react";
import { useEffect, useRef } from "react";
import type { FontFamily, FormatOp, Styles } from "./api";

const sizes = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];

/** The next size up or down the list from `size`. */
export function stepSize(size: number, step: 1 | -1): number {
  const next = step > 0 ? sizes.find((s) => s > size + 0.05) : sizes.findLast((s) => s < size - 0.05);
  return next ?? size;
}

const spacings = ["-0.5", "0", "0.5", "1", "2", "3"];
const weights = [["300", "Light"], ["regular", "Regular"], ["500", "Medium"], ["600", "Semibold"], ["bold", "Bold"], ["800", "Extra bold"]];
const languages = [["en", "English"], ["hi", "Hindi"], ["mr", "Marathi"], ["gu", "Gujarati"], ["ta", "Tamil"], ["fr", "French"], ["de", "German"]];

interface Props {
  fonts: FontFamily[];
  /** What the selection, or the word at the caret, has in common. */
  styles: Styles;
  /** The size on the page, for text without a size of its own. */
  size: number | null;
  disabled: boolean;
  format: (op: FormatOp) => void;
  command: (name: string) => void;
}

/** A colour well that reports only the colour finally chosen. */
function Colour({ label, value, disabled, pick }: { label: string; value: string; disabled: boolean; pick: (colour: string) => void }) {
  const input = useRef<HTMLInputElement>(null);
  const chosen = useRef(pick);
  chosen.current = pick;
  useEffect(() => {
    const field = input.current!;
    // React's onChange fires on every movement inside the picker.
    const done = () => chosen.current(field.value);
    field.addEventListener("change", done);
    return () => field.removeEventListener("change", done);
  }, []);
  useEffect(() => {
    input.current!.value = value;
  }, [value]);
  return <input ref={input} type="color" className="colour" aria-label={label} title={label} disabled={disabled} />;
}

export function FontControls({ fonts, styles, size, disabled, format, command }: Props) {
  const set = (style: string, value: string | null) => format({ op: "set", style, value });
  const toggle = (style: string, label: string, Icon: typeof Bold) => (
    <button
      disabled={disabled}
      title={label}
      aria-label={label}
      aria-pressed={styles[style] !== undefined || undefined}
      onClick={() => format({ op: "toggle", style })}
    >
      <Icon size={15} />
    </button>
  );
  const shownSize = styles.size ?? (size === null ? "" : String(Math.round(size * 10) / 10));
  const bundled = fonts.filter((f) => f.bundled);
  const others = fonts.filter((f) => !f.bundled);
  return (
    <div className="font-controls">
      <div>
        <select aria-label="Font" title="Font" className="family" disabled={disabled} value={styles.font ?? ""} onChange={(e) => set("font", e.target.value || null)}>
          <option value="">Default font</option>
          <optgroup label="Included with TypeSmith">
            {bundled.map((f) => (
              <option key={f.name}>{f.name}</option>
            ))}
          </optgroup>
          <optgroup label="Installed (may differ on a server)">
            {others.map((f) => (
              <option key={f.name}>{f.name}</option>
            ))}
          </optgroup>
        </select>
        <select aria-label="Font size" title="Font size" disabled={disabled} value={shownSize} onChange={(e) => set("size", e.target.value || null)}>
          {!sizes.includes(Number(shownSize)) && <option value={shownSize}>{shownSize}</option>}
          {sizes.map((s) => (
            <option key={s} value={String(s)}>
              {s}
            </option>
          ))}
        </select>
        <button disabled={disabled} title="Increase font size" aria-label="Increase font size" onClick={() => command("growSize")}>
          <AArrowUp size={15} />
        </button>
        <button disabled={disabled} title="Decrease font size" aria-label="Decrease font size" onClick={() => command("shrinkSize")}>
          <AArrowDown size={15} />
        </button>
        <select
          aria-label="Change case"
          title="Change case"
          disabled={disabled}
          value=""
          onChange={(e) => format({ op: "case", to: e.target.value as "upper" | "lower" | "title" })}
        >
          <option value="">Aa</option>
          <option value="upper">UPPER CASE</option>
          <option value="lower">lower case</option>
          <option value="title">Title Case</option>
        </select>
        <button disabled={disabled} title="Clear formatting" aria-label="Clear formatting" onClick={() => format({ op: "clear" })}>
          <RemoveFormatting size={15} />
        </button>
      </div>
      <div>
        {toggle("bold", "Bold", Bold)}
        {toggle("italic", "Italic", Italic)}
        {toggle("underline", "Underline", Underline)}
        {toggle("strike", "Strikethrough", Strikethrough)}
        <button
          disabled={disabled}
          title="Overline"
          aria-label="Overline"
          className="overline"
          aria-pressed={styles.overline !== undefined || undefined}
          onClick={() => format({ op: "toggle", style: "overline" })}
        >
          O
        </button>
        {toggle("super", "Superscript", Superscript)}
        {toggle("sub", "Subscript", Subscript)}
        <Colour label="Text colour" value={styles.fill ?? "#000000"} disabled={disabled} pick={(c) => set("fill", c)} />
        {toggle("highlight", "Highlight", Highlighter)}
        <Colour label="Highlight colour" value={styles.highlight || "#ffee00"} disabled={disabled} pick={(c) => set("highlight", c)} />
        <select aria-label="Character spacing" title="Character spacing" disabled={disabled} value={styles.tracking ?? ""} onChange={(e) => set("tracking", e.target.value || null)}>
          <option value="">Spacing</option>
          {spacings.map((s) => (
            <option key={s} value={s}>
              {s} pt
            </option>
          ))}
        </select>
        <select aria-label="Font weight" title="Font weight" disabled={disabled} value={styles.weight ?? ""} onChange={(e) => set("weight", e.target.value || null)}>
          <option value="">Weight</option>
          {weights.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
        <select aria-label="Language" title="Language" disabled={disabled} value={styles.lang ?? ""} onChange={(e) => set("lang", e.target.value || null)}>
          <option value="">Language</option>
          {languages.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </div>
    </div>
  );
}
