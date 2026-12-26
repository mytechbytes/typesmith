/** The JSON a document's fields are read from, as a list to show. */
export interface DataRow {
  /** What a field would be bound to. */
  path: string;
  name: string;
  depth: number;
  /** Set for a value that a field can show. */
  value: string | null;
}

/** As many entries of each list as are shown. */
const LIMIT = 20;

/** A name the engine accepts in a path. */
const usable = (key: string) => /^[\p{L}\p{N}_\- ]+$/u.test(key) && key.trim() === key;

/** How a value prints, or `null` if a field cannot show it. */
export function shown(value: unknown): string | null {
  if (typeof value === "string" || typeof value === "number") return String(value);
  if (typeof value === "boolean") return value ? "Yes" : "No";
  return null;
}

export function rows(data: unknown, prefix = "", depth = 0): DataRow[] {
  if (data === null || typeof data !== "object") return [];
  const entries = Object.entries(data as Record<string, unknown>).slice(0, Array.isArray(data) ? LIMIT : undefined);
  return entries.flatMap(([name, value]) => {
    if (!usable(name)) return [];
    const path = prefix ? `${prefix}.${name}` : name;
    return [{ path, name, depth, value: shown(value) }, ...rows(value, path, depth + 1)];
  });
}

/** The value at a dotted path, `undefined` if there is none. */
export function lookup(data: unknown, path: string): unknown {
  return path.split(".").reduce<unknown>(
    (value, key) =>
      value !== null && typeof value === "object" && Object.hasOwn(value, key)
        ? (value as Record<string, unknown>)[key]
        : undefined,
    data,
  );
}

/** The values that fields and formulas need and nothing supplies. */
export function missingValues(data: unknown, uses: string[], parameters: { name: string; default: string }[]): string[] {
  const supplied = new Set(parameters.filter((p) => p.default !== "").map((p) => p.name));
  return [...new Set(uses)].filter((path) => {
    const value = lookup(data, path);
    // A list is there for totals to add up.
    return !Array.isArray(value) && shown(value) === null && !supplied.has(path);
  });
}

/** A list that rows can repeat over, with the names its items have. */
export interface DataList {
  path: string;
  keys: string[];
  /** Those of the names that hold numbers, as far as the data shows. */
  numbers?: string[];
}

const isNumber = (value: unknown) =>
  typeof value === "number" || (typeof value === "string" && value.trim() !== "" && Number.isFinite(Number(value)));

export function lists(data: unknown, prefix = ""): DataList[] {
  if (data === null || typeof data !== "object" || Array.isArray(data)) return [];
  return Object.entries(data as Record<string, unknown>).flatMap(([name, value]) => {
    if (!usable(name)) return [];
    const path = prefix ? `${prefix}.${name}` : name;
    if (!Array.isArray(value)) return lists(value, path);
    const keys = value.flatMap((item) => (item !== null && typeof item === "object" ? Object.keys(item) : []));
    const names = [...new Set(keys)].filter(usable);
    const numbers = names.filter((key) => {
      const held = value.map((item) => (item as Record<string, unknown> | null)?.[key]).filter((v) => v !== undefined && v !== null && v !== "");
      return held.length > 0 && held.every(isNumber);
    });
    return [{ path, keys: names, ...(numbers.length ? { numbers } : {}) }];
  });
}

/** What a field bound to `path` reads in a row that repeats over `list`. */
export function inRow(path: string, list: string): string {
  if (!path.startsWith(`${list}.`)) return path;
  const [index, ...rest] = path.slice(list.length + 1).split(".");
  return /^\d+$/.test(index) && rest.length ? `item.${rest.join(".")}` : path;
}

/** How one value is compared in a condition made from lists. */
export const COMPARISONS: [string, string][] = [
  ["=", "is"],
  ["!=", "is not"],
  [">", "is more than"],
  ["<", "is less than"],
  [">=", "is at least"],
  ["<=", "is at most"],
  ["empty", "is empty"],
  ["filled", "is not empty"],
];

/** The formula for a field compared with a typed value. */
export function comparison(field: string, how: string, value: string): string {
  if (how === "empty" || how === "filled") return `default(${field}, "") ${how === "empty" ? "=" : "!="} ""`;
  const text = value.trim();
  const word = text.toLowerCase();
  const literal = /^-?\d+(\.\d+)?$/.test(text)
    ? text
    : ["yes", "true"].includes(word)
      ? "true"
      : ["no", "false"].includes(word)
        ? "false"
        : text.includes('"')
          ? `'${text}'`
          : `"${text}"`;
  return `${field} ${how} ${literal}`;
}

/** The values a condition can look at: of the data, the parameters and, in a repeating row, the item. */
export function conditionFields(data: unknown, parameters: string[], list: string | null): string[] {
  const single = rows(data)
    .filter((r) => r.value !== null && !/\.\d+(\.|$)/.test(r.path))
    .map((r) => r.path);
  const item = list ? (lists(data).find((l) => l.path === list)?.keys ?? []).map((k) => `item.${k}`) : [];
  return [...new Set([...item, ...(list ? ["index"] : []), ...single, ...parameters])];
}

export function parseData(text: string | null): { data: unknown; error: string | null } {
  if (text === null) return { data: {}, error: null };
  try {
    return { data: JSON.parse(text), error: null };
  } catch (error) {
    return { data: {}, error: String(error) };
  }
}

/** Fixed text is written as a quoted string; anything else is a formula. */
export function codeContent(value: string): { text: string; formula: boolean } {
  return /^"(?:[^"\\]|\\.)*"$/.test(value)
    ? { text: value.slice(1, -1).replace(/\\(.)/g, "$1"), formula: false }
    : { text: value, formula: true };
}

export const codeValue = (text: string, formula: boolean) => (formula ? text : `"${text.replace(/["\\]/g, "\\$&")}"`);
