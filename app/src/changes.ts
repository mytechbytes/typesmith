export interface Tracked {
  id: number;
  deletion: boolean;
  /** The new words; for a deletion both are its spot. */
  from: number;
  to: number;
  words: string;
  author: string;
  date: string;
}

export interface Tracking {
  on: boolean;
  changes: Tracked[];
}

export const NOT_TRACKED: Tracking = { on: false, changes: [] };

/** What a change did, in words; spacing alone is named. */
export function describeChange({ deletion, words }: Tracked): string {
  const what = words.trim() ? `“${words.trim()}”` : "a space or line break";
  return `${deletion ? "Deleted" : "Added"} ${what}`;
}
