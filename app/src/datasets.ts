/** What a document reads from a connection, saved beside it as `report.toml`. */

import { isDatabase, type Kind } from "./connections";

export type ParamKind = "text" | "number" | "boolean" | "date";

export interface ParamDefinition {
  name: string;
  type: ParamKind;
  required: boolean;
  default: string;
}

export interface EntryDefinition {
  name: string;
  rows: "one" | "many";
  /** For a database. */
  sql: string;
  /** For a file or web address: where the rows are in what it gives. */
  records: string;
  /** For a web address: added to it. */
  path: string;
  file: string;
  /** The batch's column of email addresses. */
  email?: string;
  /** The batch's column of passwords. */
  password?: string;
}

export interface Definition {
  connection: string;
  params: ParamDefinition[];
  entries: EntryDefinition[];
  /** The query whose rows each make one PDF. Its `name` is the column that names it. */
  batch?: EntryDefinition;
}

export interface Offered {
  name: string;
  kind: Kind;
  ask: boolean;
}

export interface ReportInfo {
  definition: Definition | null;
  problem: string | null;
  carried: Offered | null;
  from_file: boolean;
}

export const EMPTY: Definition = { connection: "", params: [], entries: [] };

export const entry = (): EntryDefinition => ({ name: "", rows: "many", sql: "", records: "", path: "", file: "" });

/** The names a query uses that are not yet parameters. */
export function unnamed(definition: Definition): string[] {
  const known = new Set(definition.params.map((p) => p.name));
  const found = new Set<string>();
  const queries = definition.batch ? [...definition.entries, definition.batch] : definition.entries;
  for (const { sql, path } of queries) {
    // A MongoDB pipeline is JSON, where a value's `:` follows a key's, `[` or `,`.
    const pipeline = sql.trimStart().startsWith("{");
    // Text and comments are not queries, and `::` is a cast.
    const bare = pipeline
      ? sql.replace(/"(?:[^"\\]|\\.)*"/g, "_")
      : sql.replace(/'(?:[^']|'')*'|"(?:[^"]|"")*"|--[^\n]*|\/\*[\s\S]*?\*\/|::/g, " ");
    const names = pipeline ? /(?<=[:[,]\s*):([A-Za-z_]\w*)(\.\w+)?/g : /:([A-Za-z_]\w*)(\.\w+)?/g;
    for (const [, name, column] of bare.matchAll(names)) if (!column) found.add(name);
    for (const [, name] of path.matchAll(/\{([A-Za-z_]\w*)\}/g)) found.add(name);
  }
  return [...found].filter((name) => !known.has(name));
}

/** What is left out of an entry that its kind of connection does not use. */
export function fitted(definition: Definition, kind: Kind | undefined): Definition {
  if (!kind) return definition;
  const database = isDatabase(kind);
  const fit = (e: EntryDefinition): EntryDefinition => ({
    ...e,
    sql: database ? e.sql : "",
    records: database ? "" : e.records,
    path: kind === "rest" ? e.path : "",
  });
  return {
    ...definition,
    entries: definition.entries.map(fit),
    ...(definition.batch ? { batch: fit(definition.batch) } : {}),
  };
}
