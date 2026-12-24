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

export interface References {
  contents: Contents[];
  notes: Note[];
}

export const NONE: References = { contents: [], notes: [] };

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
