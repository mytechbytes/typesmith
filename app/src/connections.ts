/** Saved connections to data, as the app keeps them. */

export type Kind = "json" | "csv" | "rest" | "postgres";

export const KINDS: { kind: Kind; label: string }[] = [
  { kind: "json", label: "JSON" },
  { kind: "csv", label: "CSV" },
  { kind: "rest", label: "REST (web address)" },
  { kind: "postgres", label: "PostgreSQL" },
];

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
  | { type: "postgres"; host: string; port: number; database: string; user: string; tls: boolean; ca_file: string };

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
      return { type: "postgres", host: "localhost", port: 5432, database: "", user: "", tls: true, ca_file: "" };
  }
}

/** What the secret is called, or nothing when none is used. */
export function secretLabel(source: Source): string | null {
  if (source.type === "postgres") return "Password";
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

/** A name for data in the document, made from the connection's. */
export const dataKey = (name: string) => name.replace(/[^\p{L}\p{N}_]+/gu, "_");
