export interface CodeField {
  name: string;
  kind: "text" | "number" | "bool" | "date";
  value: string;
}

export interface CodeItem {
  from: number;
  to: number;
  kind: "import" | "set" | "show" | "variable" | "function" | "code";
  title: string;
  source: string;
  fields: CodeField[];
}

export const KINDS: Record<CodeItem["kind"], string> = {
  import: "Import",
  set: "Set rule",
  show: "Show rule",
  variable: "Variable",
  function: "Function",
  code: "Code",
};

/** Ready-made code to start from. */
export const EXAMPLES: { name: string; code: string }[] = [
  { name: "Blank", code: "#" },
  { name: "Variable", code: '#let company = "Your Company"' },
  { name: "Set rule: text size", code: "#set text(size: 11pt)" },
  { name: "Show rule: heading colour", code: '#show heading: set text(fill: rgb("#1a5fd0"))' },
  { name: "Function: shaded note", code: "#let note(body) = block(fill: luma(240), inset: 8pt, body)" },
  { name: "Numbered counter", code: '#counter("item").step()#context counter("item").display()' },
  { name: "Current page number", code: "#context counter(page).display()" },
  {
    name: "Current section name",
    code: "#context { let found = query(heading.where(level: 1).before(here())); if found.len() > 0 { found.last().body } }",
  },
  { name: "Metadata (not printed)", code: '#metadata("note")' },
];
