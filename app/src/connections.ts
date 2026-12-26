/** Saved connections to data, as the app keeps them. */

export type ServerKind = "postgres" | "mysql" | "sqlserver" | "oracle";
export type Kind = "json" | "csv" | "rest" | ServerKind | "sqlite" | "mongodb";

export const KINDS: { kind: Kind; label: string }[] = [
  { kind: "json", label: "JSON" },
  { kind: "csv", label: "CSV" },
  { kind: "rest", label: "REST (web address)" },
  { kind: "postgres", label: "PostgreSQL" },
  { kind: "mysql", label: "MySQL / MariaDB" },
  { kind: "sqlserver", label: "SQL Server" },
  { kind: "oracle", label: "Oracle" },
  { kind: "sqlite", label: "SQLite" },
  { kind: "mongodb", label: "MongoDB" },
];

export const PORTS = { postgres: 5432, mysql: 3306, sqlserver: 1433, oracle: 1521, mongodb: 27017 };

/** Whether data is asked for with a query. */
export const isDatabase = (kind: Kind | undefined) => kind !== undefined && !["json", "csv", "rest"].includes(kind);

export type AuthKind = "none" | "basic" | "bearer" | "header";

export type Source =
  | { type: "json"; path: string; text: string }
  | { type: "csv"; path: string; delimiter: string; header: boolean; numbers: boolean }
  | {
      type: "rest";
      url: string;
      method: "GET" | "POST";
      headers: Record<string, string>;
      auth: { kind: "none" } | { kind: "basic"; user: string } | { kind: "bearer" } | { kind: "header"; name: string };
      body: string;
      records: string;
    }
  | ({ type: ServerKind } & Server)
  | { type: "sqlite"; path: string }
  | ({ type: "mongodb"; auth_source: string; srv: boolean } & Server);

export interface Server {
  host: string;
  port: number;
  database: string;
  user: string;
  tls: boolean;
  ca_file: string;
}

export type Connection = { name: string } & Source;

export interface Saved {
  connection: Connection;
  has_secret: boolean;
}

export function blank(kind: Kind): Source {
  switch (kind) {
    case "json":
      return { type: "json", path: "", text: "" };
    case "csv":
      return { type: "csv", path: "", delimiter: ",", header: true, numbers: true };
    case "rest":
      return { type: "rest", url: "https://", method: "GET", headers: {}, auth: { kind: "none" }, body: "", records: "" };
    case "postgres":
    case "mysql":
    case "sqlserver":
      return { type: kind, host: "localhost", port: PORTS[kind], database: "", user: "", tls: true, ca_file: "" };
    // An Oracle listener takes plain connections unless it is set up for TCPS.
    case "oracle":
      return { type: kind, host: "localhost", port: PORTS.oracle, database: "", user: "", tls: false, ca_file: "" };
    case "sqlite":
      return { type: "sqlite", path: "" };
    case "mongodb":
      return { type: "mongodb", host: "localhost", port: PORTS.mongodb, database: "", user: "", tls: true, ca_file: "", auth_source: "", srv: false };
  }
}

/** What the secret is called, or nothing when none is used. */
export function secretLabel(source: Source): string | null {
  if (source.type === "postgres" || source.type === "mysql" || source.type === "sqlserver" || source.type === "oracle") return "Password";
  if (source.type === "mongodb") return source.user ? "Password" : null;
  if (source.type !== "rest") return null;
  return { none: null, basic: "Password", bearer: "Token", header: "Key" }[source.auth.kind];
}

/** One header per line, as `Name: value`. Lines without a colon are left out. */
export function parseHeaders(text: string): Record<string, string> {
  return Object.fromEntries(
    text
      .split("\n")
      .map((line) => [line.slice(0, line.indexOf(":")).trim(), line.slice(line.indexOf(":") + 1).trim()])
      .filter(([name], i) => name && text.split("\n")[i].includes(":")),
  );
}

export const writeHeaders = (headers: Record<string, string>) =>
  Object.entries(headers)
    .map(([name, value]) => `${name}: ${value}`)
    .join("\n");
