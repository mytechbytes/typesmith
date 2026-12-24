import type { Component } from "./api";
import { Choice, Colour, Field, points, Size, written } from "./fields";

interface Props {
  component: Component;
  change: (component: Component) => void;
  remove: (keep: boolean) => void;
}

const names = {
  box: "Container", columns: "Columns", divider: "Divider", spacer: "Spacer", rectangle: "Rectangle",
  square: "Square", circle: "Circle", ellipse: "Ellipse", line: "Line",
};

export const isShape = (kind: Component["kind"]) => ["rectangle", "square", "circle", "ellipse", "line"].includes(kind);

/** Column widths as shares, written `1, 2, 1`. */
const shares = (widths: string[]) => widths.map((w) => w.replace("fr", "")).join(", ");
const widths = (text: string) =>
  text
    .split(/[,\s]+/)
    .filter((part) => Number(part) > 0)
    .map((part) => `${Number(part)}fr`);

const measure = (component: Component, change: Props["change"], key: "inset" | "radius" | "above" | "below" | "gutter", label: string) => (
  <Field label={label} type="number" unit="pt" value={points(component[key])} commit={(v) => change({ ...component, [key]: written(v) })} />
);

export function ComponentDesign({ component, change, remove }: Props) {
  const set = (patch: Partial<Component>) => change({ ...component, ...patch });
  const kind = component.kind;
  return (
    <>
      <strong>{names[kind]}</strong>
      {(kind === "box" || kind === "divider") && (
        // A percentage of the width around it; 100% fills it.
        <Size label={kind === "box" ? "Width" : "Length"} value={component.width} shown={453} set={(v) => set({ width: v ?? "100%" })} />
      )}
      {kind === "box" && (
        <>
          <Size label="Height" value={component.height} shown={72} set={(height) => set({ height })} />
          {measure(component, change, "inset", "Padding")}
          {measure(component, change, "above", "Space before")}
          {measure(component, change, "below", "Space after")}
        </>
      )}
      {isShape(kind) && (
        <>
          <Size
            label={kind === "line" ? "Length" : "Width"}
            value={component.width}
            shown={113}
            set={(v) => set({ width: v ?? "4cm" })}
          />
          {(kind === "rectangle" || kind === "ellipse") && (
            <Size label="Height" value={component.height} shown={57} set={(height) => set({ height })} />
          )}
          {kind === "line" && (
            <Field
              label="Angle"
              type="number"
              unit="°"
              value={parseFloat(component.angle ?? "0").toString()}
              commit={(v) => set({ angle: `${Number(v) || 0}deg` })}
            />
          )}
          <label>
            <input type="checkbox" checked={component.inline} onChange={(e) => set({ inline: e.target.checked, align: null })} />
            In a line of text
          </label>
          {!component.inline && (
            <Choice
              label="Alignment"
              value={component.align ?? ""}
              options={[["", "Not set"], ["left", "Left"], ["center", "Centre"], ["right", "Right"]]}
              pick={(align) => set({ align: align || null })}
            />
          )}
        </>
      )}
      {kind === "spacer" && <Size label="Size" value={component.height} shown={12} set={(v) => set({ height: v ?? "12pt" })} />}
      {kind === "columns" && (
        <>
          <Field
            label="Column widths"
            value={shares(component.widths)}
            commit={(v) => widths(v).length > 1 && set({ widths: widths(v) })}
          />
          <p className="hint">One share for each column, such as 1, 2.</p>
          {measure(component, change, "gutter", "Gap")}
        </>
      )}
      <div className="row">
        <button type="button" onClick={() => remove(false)}>
          Remove
        </button>
        {(kind === "box" || kind === "columns") && (
          <button type="button" onClick={() => remove(true)}>
            Remove, keep text
          </button>
        )}
      </div>
    </>
  );
}

export function ComponentStyles({ component, change }: Omit<Props, "remove">) {
  const kind = component.kind;
  if (kind === "columns" || kind === "spacer") return null;
  const lined = kind === "divider" || kind === "line";
  const filled = !lined;
  const rounded = kind === "box" || kind === "rectangle" || kind === "square";
  const set = (patch: Partial<Component>) => change({ ...component, ...patch });
  return (
    <>
      <strong>{names[kind]}</strong>
      <Field
        label={lined ? "Thickness" : "Border width"}
        type="number"
        unit="pt"
        value={points(component.stroke)}
        commit={(v) =>
          set(
            Number(v) > 0
              ? { stroke: `${v}pt` }
              : // A line without a thickness would not be there.
                !lined
                ? { stroke: null, strokeColor: null, strokeStyle: null }
                : {},
          )
        }
      />
      {component.stroke && (
        <>
          <label>
            Colour
            <Colour value={component.strokeColor ?? "#000000"} pick={(strokeColor) => set({ strokeColor })} />
          </label>
          <Choice
            label="Line style"
            value={component.strokeStyle ?? ""}
            options={[["", "Solid"], ["dashed", "Dashed"], ["dotted", "Dotted"]]}
            pick={(style) => set({ strokeStyle: style || null })}
          />
        </>
      )}
      {rounded && measure(component, change, "radius", "Corner radius")}
      {filled && (
        <>
          <label>
            <input type="checkbox" checked={component.fill !== null} onChange={(e) => set({ fill: e.target.checked ? "#eeeeee" : null })} />
            Background
            {component.fill !== null && <Colour value={component.fill} pick={(fill) => set({ fill })} />}
          </label>
        </>
      )}
    </>
  );
}
