import { useState, type ReactNode } from "react";
import type { Component, ComponentState, Inline, InlineState, FontFamily, FormatOp, ParagraphOp, Picture, Placed, PlacedPicture, StyleInfo, StyleOp, Styles } from "./api";
import { TableSettings, type TableAction } from "./TableSettings";
import { RepeatSettings } from "./RepeatSettings";
import { CodeSettings } from "./CodeSettings";
import type { DataList } from "./data";
import { BlockConditions, TableConditions, WatermarkSettings } from "./Conditions";
import type { Code, Condition, Watermark } from "./api";
import type { Scope } from "./tables";
import type { TableState } from "./api";
import { ParagraphLayout } from "./ParagraphControls";
import { ComponentDesign, ComponentStyles, isShape } from "./ComponentSettings";
import { InlineSettings } from "./InlineSettings";
import { Choice, Colour, Field, points, Size, written } from "./fields";
import { escapeMarkup, isPlain, plainText } from "./pictures";

interface Props {
  /** The selected picture, if there is one. */
  picture: Placed | undefined;
  change: (picture: Picture) => void;
  paragraph: Styles;
  arrange: (op: ParagraphOp) => void;
  character: Styles;
  format: (op: FormatOp) => void;
  styles: StyleInfo[];
  restyle: (op: StyleOp) => void;
  fonts: FontFamily[];
  disabled: boolean;
  /** The component the caret is in. */
  component: ComponentState | null;
  reshape: (component: Component) => void;
  remove: (keep: boolean) => void;
  /** The link, badge or indicator at the caret. */
  inline: InlineState | null;
  restyleInline: (item: Inline) => void;
  removeInline: (keep: boolean) => void;
  /** The table the caret is in. */
  table: TableState | null;
  changeTable: (change: TableAction) => void;
  lists: DataList[];
  /** The values a condition can look at. */
  conditionFields: string[];
  conditions: Condition[];
  addCondition: (when: string) => void;
  changeCondition: (at: number, when: string) => void;
  removeCondition: (at: number) => void;
  watermark: Watermark | null;
  setWatermark: (mark: Watermark | null) => void;
  changeCode: (at: number, code: Code) => void;
  /** The form for the document's template, if it has one. */
  settings: ReactNode;
  /** The caption of the table at the caret. */
  tableCaption: ReactNode;
  removeCode: (at: number) => void;
  selectCells: (scope: Scope) => void;
  /** Title and author. */
  document: ReactNode;
}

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

export function Inspector(props: Props) {
  const [tab, setTab] = useState<"design" | "styles">("design");
  const { picture, change, paragraph, arrange, disabled, component, reshape, remove, inline, restyleInline, removeInline, table, changeTable, selectCells, lists } = props;
  if (disabled)
    return (
      <>
        {props.settings}
        {props.document}
      </>
    );
  return (
    <div className="inspector" data-keeps-focus>
      <div className="inspector-tabs" role="tablist">
        {(["design", "styles"] as const).map((name) => (
          <button key={name} role="tab" aria-selected={tab === name} onClick={() => setTab(name)}>
            {name === "design" ? "Design" : "Styles"}
          </button>
        ))}
      </div>
      {!picture && !table && !inline && !component && tab === "design" && props.settings}
      {!picture && table && tab === "design" && <TableSettings table={table} change={changeTable} select={selectCells} />}
      {!picture && table && tab === "design" && props.tableCaption}
      {!picture && table && tab === "design" && <RepeatSettings table={table} lists={lists} change={changeTable} />}
      {!picture && table && tab === "design" && (
        <TableConditions table={table} fields={props.conditionFields} change={changeTable} />
      )}
      {!picture && inline && tab === "design" && (
        <InlineSettings item={inline.item} change={restyleInline} remove={removeInline} />
      )}
      {!picture && component && tab === "design" && (
        <ComponentDesign component={component.component} change={reshape} remove={remove} />
      )}
      {!picture && component && tab === "styles" && <ComponentStyles component={component.component} change={reshape} />}
      {!(component && isShape(component.component.kind)) && !(picture && "code" in picture) && <strong>{picture ? "Picture" : "Text"}</strong>}
      {tab === "design" && picture && "picture" in picture && <PictureDesign found={picture} change={change} />}
      {tab === "styles" && picture && "picture" in picture && <PictureStyles picture={picture.picture} change={change} />}
      {tab === "design" && picture && "code" in picture && (
        <CodeSettings
          key={`${picture.from} ${picture.code.value}`}
          found={picture}
          change={(code) => props.changeCode(picture.from, code)}
          remove={() => props.removeCode(picture.from)}
        />
      )}
      {tab === "design" && !picture && !(component && isShape(component.component.kind)) && (
        <>
          <Choice
            label="Alignment"
            value={paragraph.align ?? "left"}
            options={[["left", "Left"], ["center", "Centre"], ["right", "Right"], ["justify", "Justify"]]}
            pick={(value) => arrange({ op: "set", style: "align", value })}
          />
          <ParagraphLayout styles={paragraph} disabled={false} apply={arrange} />
          <hr />
          {!table && (
            <>
              <BlockConditions
                conditions={props.conditions}
                fields={props.conditionFields}
                add={props.addCondition}
                edit={props.changeCondition}
                remove={props.removeCondition}
              />
              <hr />
            </>
          )}
          <WatermarkSettings mark={props.watermark} fields={props.conditionFields} set={props.setWatermark} />
          <hr />
          <strong>Document</strong>
          {props.document}
        </>
      )}
      {tab === "styles" && !picture && !(component && isShape(component.component.kind)) && <TextStyles {...props} />}
    </div>
  );
}
