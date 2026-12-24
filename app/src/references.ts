export interface Contents {
  from: number;
  to: number;
  kind: "headings" | "figures" | "tables";
  title: string | null;
  depth: number | null;
}

export interface Note {
  from: number;
  to: number;
  kind: "foot" | "end";
  text: string;
}

export type Show = "number" | "page" | "title";

export interface Target {
  from: number;
  to: number;
  kind: "heading" | "figure" | "table" | "bookmark";
  name: string | null;
  title: string;
}

export interface Link {
  from: number;
  to: number;
  name: string;
  show: Show;
  broken: boolean;
}

export interface References {
  contents: Contents[];
  notes: Note[];
  targets: Target[];
  links: Link[];
  numbering: { headings: boolean; chapters: boolean };
}

export const NONE: References = {
  contents: [],
  notes: [],
  targets: [],
  links: [],
  numbering: { headings: false, chapters: false },
};

export const TARGETS: Record<Target["kind"], string> = {
  heading: "Headings",
  figure: "Figures",
  table: "Tables",
  bookmark: "Bookmarks",
};

const SHOWS: Record<Show, string> = { number: "Number", page: "Page number", title: "Title or caption" };

/** What a reference to a target can show: a bookmark has only its page. */
export function shows(kind: Target["kind"] | undefined): [Show, string][] {
  const all = Object.entries(SHOWS) as [Show, string][];
  return kind === "bookmark" ? all.filter(([show]) => show === "page") : all;
}

/** The table holding the caret, among those that have a caption. */
export function captionAt(targets: Target[], at: number): Target | undefined {
  return targets.filter((t) => t.kind === "table" && t.from <= at && at <= t.to).pop();
}

export const CONTENTS: Record<Contents["kind"], string> = {
  headings: "Table of contents",
  figures: "List of figures",
  tables: "List of tables",
};

/** Notes with the number each is printed with: the two kinds count apart. */
export function numbered(notes: Note[]): (Note & { number: number })[] {
  const count = { foot: 0, end: 0 };
  return notes.map((note) => ({ ...note, number: ++count[note.kind] }));
}
