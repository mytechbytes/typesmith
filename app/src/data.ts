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
}

export function lists(data: unknown, prefix = ""): DataList[] {
  if (data === null || typeof data !== "object" || Array.isArray(data)) return [];
  return Object.entries(data as Record<string, unknown>).flatMap(([name, value]) => {
    if (!usable(name)) return [];
    const path = prefix ? `${prefix}.${name}` : name;
    if (!Array.isArray(value)) return lists(value, path);
    const keys = value.flatMap((item) => (item !== null && typeof item === "object" ? Object.keys(item) : []));
    return [{ path, keys: [...new Set(keys)].filter(usable) }];
  });
}

/** What a field bound to `path` reads in a row that repeats over `list`. */
export function inRow(path: string, list: string): string {
  if (!path.startsWith(`${list}.`)) return path;
  const [index, ...rest] = path.slice(list.length + 1).split(".");
  return /^\d+$/.test(index) && rest.length ? `item.${rest.join(".")}` : path;
}

export function parseData(text: string | null): { data: unknown; error: string | null } {
  if (text === null) return { data: {}, error: null };
  try {
    return { data: JSON.parse(text), error: null };
  } catch (error) {
    return { data: {}, error: String(error) };
  }
}
