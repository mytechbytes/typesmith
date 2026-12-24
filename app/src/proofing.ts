/** Spelling, grammar and accessibility findings, and the words the writer accepts. */
export interface Fix {
  label: string;
  from: number;
  to: number;
  text: string;
}

export interface Finding {
  from: number;
  to: number;
  kind: string;
  message: string;
  words: string;
  spelling: boolean;
  fixes: Fix[];
}

export interface Report {
  language: Finding[];
  accessibility: Finding[];
}

export const NOTHING_FOUND: Report = { language: [], accessibility: [] };

export interface Counts {
  words: number;
  characters: number;
  withoutSpaces: number;
}

export interface WordCounts {
  all: Counts;
  selected: Counts | null;
}

export const DIALECTS = [
  ["british", "British English"],
  ["american", "American English"],
  ["canadian", "Canadian English"],
  ["australian", "Australian English"],
  ["indian", "Indian English"],
] as const;

/** Names a finding across checks, for ignoring it until the app is closed. */
export const findingKey = (found: Finding) => `${found.kind} ${found.words} ${found.message}`;

export function parseWords(stored: string | null): string[] {
  try {
    const words: unknown = JSON.parse(stored ?? "[]");
    return Array.isArray(words) ? words.filter((w): w is string => typeof w === "string") : [];
  } catch {
    return [];
  }
}

export function countText({ all, selected }: WordCounts): string {
  const of = (n: number) => `${n} ${n === 1 ? "word" : "words"}`;
  return selected ? `${selected.words} of ${of(all.words)}` : of(all.words);
}

export function countDetail({ all, selected }: WordCounts): string {
  const c = selected ?? all;
  return `${selected ? "Selection" : "Document"}: ${c.characters} characters, ${c.withoutSpaces} without spaces`;
}
