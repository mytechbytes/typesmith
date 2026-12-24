import { useState } from "react";
import type { Edges, Line, TableOp, TableState } from "./api";
import { Choice, Colour, Field } from "./fields";
import type { Scope } from "./tables";

/** An operation on the table, less the offsets it applies to. */
export type TableChange = TableOp extends infer Op ? (Op extends TableOp ? Omit<Op, "at" | "to"> : never) : never;
export type TableAction = Exclude<TableChange, { op: "insert" | "move" }>;

interface Props {
  table: TableState;
  change: (change: TableAction) => void;
}

/** The buttons above the page while the caret is in a table. */
export function TableBar({ table, change, selection }: Props & { selection: boolean }) {
  const button = (label: string, action: TableAction, disabled = false) => (
    <button disabled={disabled} onClick={() => change(action)}>
      {label}
    </button>
  );
  const toggle = (label: string, on: boolean, action: TableAction) => (
    <button aria-pressed={on} onClick={() => change(action)}>
      {label}
    </button>
  );
  const header = table.row < table.headerRows;
  const footer = table.row >= table.rows - table.footerRows;
  return (
    <div className="find-bar header-bar table-bar" role="toolbar" aria-label="Table" data-keeps-focus>
      <strong>Table</strong>
      {button("Row above", { op: "insertRow", below: false })}
      {button("Row below", { op: "insertRow", below: true })}
      {button("Column left", { op: "insertColumn", right: false })}
      {button("Column right", { op: "insertColumn", right: true })}
      {button("Delete row", { op: "deleteRow" })}
      {button("Delete column", { op: "deleteColumn" })}
      {button("Merge cells", { op: "merge" }, !selection)}
      {button("Split cell", { op: "split" }, !table.merged)}
      {toggle("Header row", header, { op: "header", on: !header })}
      {toggle("Footer row", footer, { op: "footer", on: !footer })}
      {table.headerRows > 0 && toggle("Repeat header", table.repeatHeader, { op: "repeat", on: !table.repeatHeader })}
      {table.footerRows > 0 && toggle("Repeat footer", table.repeatFooter, { op: "repeatFooter", on: !table.repeatFooter })}
      {button("Delete table", { op: "delete" })}
    </div>
  );
}

const SCOPES: [Scope, string][] = [
  ["row", "Row"],
  ["column", "Column"],
  ["header", "Header"],
  ["body", "Body"],
  ["footer", "Footer"],
  ["table", "Table"],
];

/** The lines a preset draws with the pen, and those it removes. */
export function preset(name: string, pen: Line): Edges {
  const all = (outer: Line | null, insideH: Line | null, insideV: Line | null): Edges => ({
    top: outer,
    bottom: outer,
    left: outer,
    right: outer,
    insideH,
    insideV,
  });
  switch (name) {
    case "none":
      return all(null, null, null);
    case "all":
      return all(pen, pen, pen);
    case "outer":
      return all(pen, null, null);
    case "inner":
      return all(null, pen, pen);
    case "rows":
      return { top: pen, bottom: pen, insideH: pen, left: null, right: null, insideV: null };
    case "columns":
      return { left: pen, right: pen, insideV: pen, top: null, bottom: null, insideH: null };
    default:
      // A heavy frame that leaves the inner lines as they are.
      return { top: heavy(pen), bottom: heavy(pen), left: heavy(pen), right: heavy(pen) };
  }
}

const heavy = (pen: Line): Line => ({ width: Math.max(2, pen.width * 2), color: "#000000", style: "solid" });

/** Borders, fills and sizes, in the inspector. */
export function TableSettings({ table, change, select }: Props & { select: (scope: Scope) => void }) {
  const [pen, setPen] = useState<Line & { none: boolean }>({ width: 1, color: "#000000", style: "solid", none: false });
  const line: Line = { width: pen.width, color: pen.color, style: pen.style };
  return (
    <>
      <strong>Table</strong>
      <p className="hint">
        Row {table.row + 1} of {table.rows}, column {table.column + 1} of {table.columns}
      </p>
      <span>Select</span>
      <div className="buttons">
        {SCOPES.map(([scope, name]) => (
          <button key={scope} aria-label={`Select ${scope}`} onClick={() => select(scope)}>
            {name}
          </button>
        ))}
      </div>
      <label>
        Fill
        <Colour value={table.fill?.startsWith("#") ? table.fill.slice(0, 7) : "#ffffff"} pick={(fill) => change({ op: "style", fill })} />
        <button onClick={() => change({ op: "style", fill: "none" })}>No fill</button>
        <button onClick={() => change({ op: "style", fill: "" })}>Reset</button>
      </label>
      <Choice
        label="Across"
        value={table.align ?? ""}
        options={[["", "Default"], ["left", "Left"], ["center", "Centre"], ["right", "Right"]]}
        pick={(align) => change({ op: "style", align })}
      />
      <Choice
        label="Down"
        value={table.vertical ?? ""}
        options={[["", "Default"], ["top", "Top"], ["horizon", "Middle"], ["bottom", "Bottom"]]}
        pick={(vertical) => change({ op: "style", vertical })}
      />
      <Field label="Padding" value={table.padding ?? ""} commit={(padding) => change({ op: "style", padding })} />
      <label>
        <input
          type="checkbox"
          checked={table.band !== null}
          onChange={(e) => change({ op: "band", color: e.target.checked ? "#f3f6fa" : null })}
        />
        Shade alternate rows
        {table.band !== null && <Colour value={table.band.slice(0, 7)} pick={(color) => change({ op: "band", color })} />}
      </label>
      <strong>Borders</strong>
      <div className="buttons">
        {[
          ["none", "No borders"],
          ["all", "All"],
          ["outer", "Outer"],
          ["inner", "Inner"],
          ["rows", "Rows only"],
          ["columns", "Columns only"],
          ["dark", "Dark outer"],
        ].map(([name, label]) => (
          <button key={name} onClick={() => change({ op: "borders", edges: preset(name, line) })}>
            {label}
          </button>
        ))}
      </div>
      <Choice
        label="Line"
        value={pen.none ? "none" : pen.style}
        options={[["solid", "Solid"], ["dashed", "Dashed"], ["dotted", "Dotted"], ["none", "No line"]]}
        pick={(value) => setPen({ ...pen, none: value === "none", style: value === "none" ? pen.style : (value as Line["style"]) })}
      />
      <label>
        Thickness
        <select aria-label="Thickness" value={pen.width} onChange={(e) => setPen({ ...pen, width: Number(e.target.value) })}>
          {[0.5, 1, 1.5, 2, 3, 4].map((width) => (
            <option key={width} value={width}>
              {width} pt
            </option>
          ))}
        </select>
        <Colour value={pen.color} pick={(color) => setPen((old) => ({ ...old, color }))} />
      </label>
      <span>Draw one edge</span>
      <div className="buttons">
        {(
          [
            ["top", "Top"],
            ["bottom", "Bottom"],
            ["left", "Left"],
            ["right", "Right"],
            ["insideH", "Inside across"],
            ["insideV", "Inside down"],
          ] as const
        ).map(([edge, label]) => (
          <button key={edge} onClick={() => change({ op: "borders", edges: { [edge]: pen.none ? null : line } })}>
            {label}
          </button>
        ))}
      </div>
      <strong>Size</strong>
      <Field
        label="Table width"
        type="number"
        unit="%"
        value={String(table.percent)}
        commit={(v) => Number(v) >= 1 && change({ op: "width", percent: Math.min(100, Math.round(Number(v))) })}
      />
      <Field label="Column width" value={table.columnWidth} commit={(v) => change({ op: "size", width: v || "auto", height: null })} />
      <Field label="Row height" value={table.rowHeight} commit={(v) => change({ op: "size", width: null, height: v || "auto" })} />
      <p className="hint">For example 3cm, 40pt or auto. Widths can also be shares, such as 2fr.</p>
      <div className="buttons">
        <button onClick={() => change({ op: "distribute", columns: true })}>Even columns</button>
        <button onClick={() => change({ op: "distribute", columns: false })}>Even rows</button>
        <button onClick={() => change({ op: "autoFit" })}>Fit to contents</button>
      </div>
    </>
  );
}
