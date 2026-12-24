import type { TableOp, TableState } from "./api";
import { Field } from "./fields";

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
      {button("Delete table", { op: "delete" })}
    </div>
  );
}

/** Sizes, in the inspector. */
export function TableSettings({ table, change }: Props) {
  return (
    <>
      <strong>Table</strong>
      <p className="hint">
        Row {table.row + 1} of {table.rows}, column {table.column + 1} of {table.columns}
      </p>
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
