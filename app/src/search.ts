/** Finding a button or menu item by name, and saying where it lives. */
import { commands, ribbon } from "./commands";

export interface Entry {
  /** From the tab or menu down, ending with the item's own name. */
  path: string[];
  /** The command to run, or else the control to use on the ribbon. */
  run: { command: string } | { tab: string; group: string; control: string };
  /** More words that find it. */
  more: string;
  later?: number;
  needsDocument?: boolean;
}

/** Controls on the ribbon that are not plain commands, by tab and group. */
const CONTROLS: [string, string, string[]][] = [
  ["Home", "Font", [
    "Font", "Font size", "Increase font size", "Decrease font size", "Change case", "Clear formatting", "Bold", "Italic",
    "Underline", "Strikethrough", "Overline", "Superscript", "Subscript", "Text colour", "Highlight", "Highlight colour",
    "Character spacing", "Font weight", "Language",
  ]],
  ["Home", "Paragraph", [
    "Bulleted list", "Numbered list", "Move list item out (Shift+Tab)", "Move list item in (Tab)", "Restart numbering at 1",
    "Continue numbering from the list before", "Align left", "Centre", "Align right", "Justify", "Line spacing",
    "Show formatting symbols",
  ]],
  ["Home", "Styles", ["Style", "Modify", "New"]],
  ["Layout", "Indent and spacing", [
    "Left", "Right", "First line", "Hanging", "Before", "After", "Keep lines together", "Keep with next", "Page break before",
  ]],
  ["View", "Show", ["Grid spacing"]],
];

/** Items that are only in the menu bar. */
const MENU: [string[], string][] = [
  ...["Normal", "Heading 1", "Heading 2", "Heading 3", "Title", "Subtitle", "Quote"].map(
    (name): [string[], string] => [["Format", "Style", name], `style:${name.toLowerCase().replace(" ", "-")}`],
  ),
  ...(
    [
      ["Insert Row Above", "rowAbove"], ["Insert Row Below", "rowBelow"], ["Insert Column Left", "columnLeft"],
      ["Insert Column Right", "columnRight"], ["Delete Row", "deleteRow"], ["Delete Column", "deleteColumn"],
      ["Delete Table", "delete"], ["Merge Cells", "merge"], ["Split Cell", "split"], ["Header Row", "header"],
      ["Footer Row", "footer"], ["Repeat Header Rows", "repeat"], ["Distribute Columns", "evenColumns"],
      ["Distribute Rows", "evenRows"], ["Fit to Contents", "autoFit"],
    ] as const
  ).map(([name, id]): [string[], string] => [["Table", name], `table:${id}`]),
  [["File", "Close Others"], "closeOthers"],
  [["File", "Close All"], "closeAll"],
  [["Edit", "Select All"], "selectAll"],
  [["Format", "Insert Picture in Line"], "pictureInline"],
  [["View", "Fit Width"], "fitWidth"],
  [["Window", "Comments"], "panel:comments"],
  [["Window", "Changes"], "panel:changes"],
  [["Window", "Spelling and Accessibility"], "panel:proof"],
];

export const entries: Entry[] = (() => {
  const found: Entry[] = [];
  const listed = new Set<string>();
  for (const [tab, groups] of Object.entries(ribbon)) {
    for (const id of groups.flatMap((g) => g.items)) {
      if (listed.has(id)) continue;
      listed.add(id);
      const { label, help, later, needsDocument } = commands[id];
      found.push({ path: [tab, label], run: { command: id }, more: help, later, needsDocument });
    }
  }
  for (const [tab, group, names] of CONTROLS) {
    for (const control of names) {
      found.push({ path: [tab, group, control], run: { tab, group, control }, more: "", needsDocument: true });
    }
  }
  for (const [path, command] of MENU) {
    // A second name for something already listed only adds words to find it by.
    const already = found.find((e) => "command" in e.run && e.run.command === command);
    if (already) already.more += ` ${path.join(" ")}`;
    else found.push({ path, run: { command }, more: "", needsDocument: true });
  }
  return found;
})();

/** The entries that have every word typed, the closest names first. */
export function search(query: string, limit = 10): Entry[] {
  const typed = query.trim().toLowerCase();
  if (!typed) return [];
  const words = typed.split(/\s+/);
  return entries
    .flatMap((entry) => {
      const name = entry.path[entry.path.length - 1].toLowerCase();
      const path = entry.path.join(" ").toLowerCase();
      const all = `${path} ${entry.more.toLowerCase()}`;
      if (!words.every((word) => all.includes(word))) return [];
      const rank = name.startsWith(typed) ? 0
        : name.split(" ").some((part) => part.startsWith(typed)) ? 1
        : name.includes(typed) ? 2
        : words.every((word) => path.includes(word)) ? 3
        : 4;
      return [{ entry, rank }];
    })
    .sort((a, b) => a.rank - b.rank)
    .slice(0, limit)
    .map((found) => found.entry);
}
