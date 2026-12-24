export interface Setting {
  key: string;
  kind: "text" | "number" | "bool" | "date" | "group" | "code";
  /** What the document sets, or null when it uses the template's own. */
  value: string | null;
  default: string;
  help: string;
  entries: Setting[];
}

export interface Settings {
  name: string;
  settings: Setting[];
}

/** `doc-title` reads as "Doc title". */
export function settingLabel(key: string) {
  const words = key.replace(/[-_]+/g, " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** What stands in an empty box: the template's own value. */
export function ownValue(setting: Setting) {
  const own = setting.default;
  if (own === "none" || own === "auto" || own === "") return "Not set";
  return /^".*"$/.test(own) ? own.slice(1, -1) : own;
}

/** Settings the document sets come first; those only Source view can change, last. */
export function arranged(all: Setting[]) {
  const editable = all.filter((s) => s.kind !== "code" && (s.kind !== "group" || s.entries.length > 0));
  return {
    set: editable.filter((s) => s.value !== null),
    others: editable.filter((s) => s.value === null),
    source: all.filter((s) => !editable.includes(s)),
  };
}
