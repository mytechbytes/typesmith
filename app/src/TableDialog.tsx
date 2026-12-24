import { useState, type FormEvent } from "react";
import type { TableLook } from "./api";

export interface NewTable {
  rows: number;
  columns: number;
  headerRows: number;
  footerRows: number;
  percent: number;
  look: TableLook;
}

interface Props {
  insert: (table: NewTable) => void;
  close: () => void;
}

export function TableDialog({ insert, close }: Props) {
  const [table, setTable] = useState<NewTable>({
    rows: 3,
    columns: 3,
    headerRows: 1,
    footerRows: 0,
    percent: 100,
    look: "shadedHeader",
  });
  const number = (key: "rows" | "columns" | "headerRows" | "footerRows" | "percent", label: string, min: number, max: number) => (
    <label>
      {label}
      <input
        type="number"
        required
        min={min}
        max={max}
        autoFocus={key === "columns"}
        value={Number.isNaN(table[key]) ? "" : table[key]}
        onChange={(e) => setTable({ ...table, [key]: e.target.valueAsNumber })}
      />
      {key === "percent" && "%"}
    </label>
  );
  const submit = (event: FormEvent) => {
    event.preventDefault();
    insert(table);
    close();
  };
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog" role="dialog" aria-label="Insert table" onSubmit={submit}>
        <h2>Insert table</h2>
        {number("columns", "Columns", 1, 20)}
        {number("rows", "Rows, with headers and footers", 1, 200)}
        {number("headerRows", "Header rows", 0, table.rows)}
        {number("footerRows", "Footer rows", 0, Math.max(0, table.rows - table.headerRows))}
        {number("percent", "Width", 10, 100)}
        <label>
          Look
          <select value={table.look} onChange={(e) => setTable({ ...table, look: e.target.value as TableLook })}>
            <option value="shadedHeader">Borders, shaded first row</option>
            <option value="grid">Borders</option>
            <option value="noBorders">No borders</option>
          </select>
        </label>
        <div className="buttons">
          <button type="button" onClick={close}>
            Cancel
          </button>
          <button type="submit">Insert</button>
        </div>
      </form>
    </div>
  );
}
