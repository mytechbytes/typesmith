import { useState, type ReactNode } from "react";
import type { FontFamily, FormatOp, ParagraphOp, Picture, PlacedPicture, StyleInfo, StyleOp, Styles } from "./api";
import { ParagraphLayout } from "./ParagraphControls";
import { escapeMarkup, inUnit, isPlain, plainText, splitLength } from "./pictures";

interface Props {
  /** The selected picture, if there is one. */
  picture: PlacedPicture | undefined;
  change: (picture: Picture) => void;
  paragraph: Styles;
  arrange: (op: ParagraphOp) => void;
  character: Styles;
  format: (op: FormatOp) => void;
  styles: StyleInfo[];
  restyle: (op: StyleOp) => void;
  fonts: FontFamily[];
  disabled: boolean;
  /** Title and author. */
  document: ReactNode;
}

/** An input that reports its value when it is left or Return is pressed. */
function Field({ label, value, commit, type = "text", unit }: {
  label: string;
  value: string;
  commit: (value: string) => void;
  type?: "text" | "number";
  unit?: ReactNode;
}) {
  const done = (input: HTMLInputElement) => input.value !== value && commit(input.value.trim());
  return (
    <label>
      {label}
      <input
        // Another selection shows its own value.
        key={value}
        type={type}
        min={type === "number" ? "0" : undefined}
        step={type === "number" ? "any" : undefined}
        defaultValue={value}
        onBlur={(e) => done(e.currentTarget)}
        onKeyDown={(e) => e.key === "Enter" && done(e.currentTarget)}
      />
      {unit}
    </label>
  );
}

function Choice({ label, value, options, pick }: {
  label: string;
  value: string;
  options: [string, string][];
  pick: (value: string) => void;
}) {
  return (
    <label>
      {label}
      <select aria-label={label} value={value} onChange={(e) => pick(e.target.value)}>
        {options.map(([option, name]) => (
          <option key={option} value={option}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
}

const UNITS: [string, string][] = [["", "Auto"], ["cm", "cm"], ["mm", "mm"], ["in", "in"], ["pt", "pt"], ["%", "%"]];

/** A size with its unit. Changing the unit keeps the size on the page. */
function Size({ label, value, shown, set }: {
  label: string;
  value: string | null;
  /** The size on the page, in points. */
  shown: number;
  set: (value: string | null) => void;
}) {
  const [number, unit] = splitLength(value);
  return (
    <Field
      label={label}
      type="number"
      value={number}
      commit={(next) => set(Number(next) > 0 ? `${next}${unit || "cm"}` : null)}
      unit={
        <select aria-label={`${label} unit`} value={unit} onChange={(e) => set(e.target.value ? inUnit(shown, e.target.value) : null)}>
          {UNITS.map(([option, name]) => (
            <option key={option} value={option}>
              {name}
            </option>
          ))}
        </select>
      }
    />
  );
}

const points = (value: string | null) => splitLength(value)[0];
const written = (value: string) => (value === "" || !(Number(value) >= 0) ? null : `${value}pt`);

function PictureDesign({ found, change }: { found: PlacedPicture; change: (picture: Picture) => void }) {
  const picture = found.picture;
  const set = (patch: Partial<Picture>) => change({ ...picture, ...patch });
  const space = (key: "above" | "below", label: string) => (
    <Field label={label} type="number" unit="pt" value={points(picture[key])} commit={(v) => set({ [key]: written(v) })} />
  );
  const plain = isPlain(picture.caption ?? "");
  return (
    <>
      <Size label="Width" value={picture.width} shown={found.width} set={(width) => set({ width })} />
      <Size label="Height" value={picture.height} shown={found.height} set={(height) => set({ height })} />
      {picture.width && picture.height && <p className="hint">The picture is cropped to fill both.</p>}
      <label>
        <input type="checkbox" checked={picture.inline} onChange={(e) => set({ inline: e.target.checked, align: null })} />
        In a line of text
      </label>
      {!picture.inline && (
        <>
          <Choice
            label="Alignment"
            value={picture.align ?? ""}
            options={[["", "Not set"], ["left", "Left"], ["center", "Centre"], ["right", "Right"]]}
            pick={(align) => set({ align: align || null })}
          />
          {space("above", "Space before")}
          {space("below", "Space after")}
        </>
      )}
      <Field
        label={plain ? "Caption" : "Caption (Typst markup)"}
        value={plain ? plainText(picture.caption ?? "") : picture.caption!}
        commit={(v) => set({ caption: v ? (plain ? escapeMarkup(v) : v) : null })}
      />
      <Field label="Alternative text" value={picture.alt ?? ""} commit={(alt) => set({ alt: alt || null })} />
    </>
  );
}

function PictureStyles({ picture, change }: { picture: Picture; change: (picture: Picture) => void }) {
  const set = (patch: Partial<Picture>) => change({ ...picture, ...patch });
  const measure = (key: "radius" | "padding", label: string) => (
    <Field label={label} type="number" unit="pt" value={points(picture[key])} commit={(v) => set({ [key]: written(v) })} />
  );
  return (
    <>
      <Field
        label="Border width"
        type="number"
        unit="pt"
        value={points(picture.border)}
        commit={(v) =>
          set(Number(v) > 0 ? { border: `${v}pt` } : { border: null, borderColor: null, borderStyle: null })
        }
      />
      {picture.border && (
        <>
          <label>
            Border colour
            <Colour value={picture.borderColor ?? "#000000"} pick={(borderColor) => set({ borderColor })} />
          </label>
          <Choice
            label="Border style"
            value={picture.borderStyle ?? ""}
            options={[["", "Solid"], ["dashed", "Dashed"], ["dotted", "Dotted"]]}
            pick={(style) => set({ borderStyle: style || null })}
          />
        </>
      )}
      {measure("radius", "Corner radius")}
      {measure("padding", "Padding")}
      <label>
        <input type="checkbox" checked={picture.fill !== null} onChange={(e) => set({ fill: e.target.checked ? "#eeeeee" : null })} />
        Background
        {picture.fill !== null && <Colour value={picture.fill} pick={(fill) => set({ fill })} />}
      </label>
    </>
  );
}

function TextStyles({ character, format, paragraph, styles, restyle, fonts }: Props) {
  const set = (style: string, value: string) => format({ op: "set", style, value: value || null });
  const toggle = (style: string, label: string) => (
    <label>
      <input type="checkbox" checked={character[style] !== undefined} onChange={() => format({ op: "toggle", style })} />
      {label}
    </label>
  );
  return (
    <>
      <Choice
        label="Paragraph style"
        value={paragraph.style ?? ""}
        options={[...(paragraph.style ? [] : [["", "Mixed"] as [string, string]]), ...styles.map((s): [string, string] => [s.id, s.name])]}
        pick={(id) => id && restyle({ op: "apply", id })}
      />
      <Choice
        label="Font"
        value={character.font ?? ""}
        options={[["", "Default"], ...fonts.map((f): [string, string] => [f.name, f.name])]}
        pick={(v) => set("font", v)}
      />
      <Field label="Size" type="number" unit="pt" value={character.size ?? ""} commit={(v) => set("size", v)} />
      <Choice
        label="Weight"
        value={character.weight ?? ""}
        options={[["", "Not set"], ["300", "Light"], ["regular", "Regular"], ["500", "Medium"], ["600", "Semibold"], ["bold", "Bold"], ["800", "Extra bold"]]}
        pick={(v) => set("weight", v)}
      />
      <label>
        Colour
        <Colour value={character.fill ?? "#000000"} pick={(v) => set("fill", v)} />
      </label>
      <Field label="Character spacing" type="number" unit="pt" value={character.tracking ?? ""} commit={(v) => set("tracking", v)} />
      {toggle("italic", "Italic")}
      {toggle("underline", "Underline")}
      {toggle("strike", "Strikethrough")}
    </>
  );
}

/** A colour well that reports only the colour finally chosen. */
function Colour({ value, pick }: { value: string; pick: (colour: string) => void }) {
  return (
    <input
      key={value}
      type="color"
      className="colour"
      defaultValue={value}
      onBlur={(e) => e.target.value !== value && pick(e.target.value)}
      ref={(input) => {
        // React's onChange fires on every movement inside the picker.
        if (input) input.onchange = () => pick(input.value);
      }}
    />
  );
}

export function Inspector(props: Props) {
  const [tab, setTab] = useState<"design" | "styles">("design");
  const { picture, change, paragraph, arrange, disabled } = props;
  if (disabled) return <>{props.document}</>;
  return (
    <div className="inspector" data-keeps-focus>
      <div className="inspector-tabs" role="tablist">
        {(["design", "styles"] as const).map((name) => (
          <button key={name} role="tab" aria-selected={tab === name} onClick={() => setTab(name)}>
            {name === "design" ? "Design" : "Styles"}
          </button>
        ))}
      </div>
      <strong>{picture ? "Picture" : "Text"}</strong>
      {tab === "design" && picture && <PictureDesign found={picture} change={change} />}
      {tab === "styles" && picture && <PictureStyles picture={picture.picture} change={change} />}
      {tab === "design" && !picture && (
        <>
          <Choice
            label="Alignment"
            value={paragraph.align ?? "left"}
            options={[["left", "Left"], ["center", "Centre"], ["right", "Right"], ["justify", "Justify"]]}
            pick={(value) => arrange({ op: "set", style: "align", value })}
          />
          <ParagraphLayout styles={paragraph} disabled={false} apply={arrange} />
          <hr />
          <strong>Document</strong>
          {props.document}
        </>
      )}
      {tab === "styles" && !picture && <TextStyles {...props} />}
    </div>
  );
}
