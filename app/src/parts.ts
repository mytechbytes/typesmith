import type { DataList } from "./data";

export type ChartKind = "bar-chart" | "line-chart" | "pie-chart";

export interface Chart {
  kind: ChartKind;
  list: string;
  label: string;
  value: string;
  title: string;
}

export interface Subreport {
  parents: string;
  lines: string;
  /** The column of a parent that its lines name. */
  key: string;
  /** The column of a line that names its parent. */
  match: string;
  /** The parent's column used as each block's heading. */
  heading: string;
  columns: string[];
}

/** A string as Typst writes one. */
function quoted(text: string): string {
  return `"${text.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/\n/g, "\\n")}"`;
}

/** A list of the data, empty until the data has it. */
function read(path: string): string {
  const keys = path.split(".");
  return keys.reduce((from, key, i) => `${from}.at(${quoted(key)}, default: ${i + 1 < keys.length ? "(:)" : "()"})`, "json(dc-file)");
}

export function chartCode(chart: Chart): string {
  const title = chart.title.trim() ? `, title: ${quoted(chart.title.trim())}` : "";
  return `#ts.${chart.kind}(${read(chart.list)}, label: ${quoted(chart.label)}, value: ${quoted(chart.value)}${title})`;
}

export function subreportCode(sub: Subreport): string {
  const cell = (row: string, column: string) => `#${row}.at(${quoted(column)}, default: "")`;
  const table = sub.columns.length
    ? `
    #table(
      columns: ${sub.columns.length},
      table.header(${sub.columns.map((c) => `[*#${quoted(c)}*]`).join(", ")}),
      ..lines.map(row => (${sub.columns.map((c) => `[${cell("row", c)}]`).join(", ")},)).flatten(),
    )
`
    : "";
  return `#ts.subreport(
  ${read(sub.parents)},
  ${read(sub.lines)},
  key: ${quoted(sub.key)},
  match: ${quoted(sub.match)},
  (parent, lines) => [
    == ${cell("parent", sub.heading)}
${table}  ],
)`;
}

/** The names a list's items have. */
export function keysOf(lists: DataList[], path: string): string[] {
  return lists.find((l) => l.path === path)?.keys ?? [];
}
