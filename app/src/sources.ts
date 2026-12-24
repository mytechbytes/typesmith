export interface SourceRecord {
  key: string;
  fields: Record<string, string>;
}

export interface Citation {
  from: number;
  to: number;
  key: string;
  supplement: string | null;
  prose: boolean;
}

export interface SourcesInfo {
  file: string | null;
  sources: SourceRecord[];
  cites: Citation[];
  style: string | null;
  problem: string | null;
}

export const NO_SOURCES: SourcesInfo = { file: null, sources: [], cites: [], style: null, problem: null };

export const STYLES: [string, string][] = [
  ["ieee", "IEEE"],
  ["apa", "APA"],
  ["chicago-author-date", "Chicago"],
  ["mla", "MLA"],
  ["harvard-cite-them-right", "Harvard"],
  ["vancouver", "Vancouver"],
];

export const TYPES: [string, string][] = [
  ["article", "Journal article"],
  ["book", "Book"],
  ["chapter", "Book chapter"],
  ["web", "Web page"],
  ["report", "Report"],
  ["thesis", "Thesis"],
  ["misc", "Other"],
];

const LABELS: Record<string, string> = {
  title: "Title",
  author: "Authors",
  year: "Year",
  publisher: "Publisher",
  journal: "Journal",
  volume: "Volume",
  issue: "Issue",
  pages: "Pages",
  url: "URL",
  doi: "DOI",
};

const BY_TYPE: Record<string, string[]> = {
  article: ["title", "author", "year", "journal", "volume", "issue", "pages", "doi", "url"],
  book: ["title", "author", "year", "publisher", "volume", "doi", "url"],
  chapter: ["title", "author", "year", "journal", "publisher", "pages", "doi"],
  web: ["title", "author", "year", "url"],
  report: ["title", "author", "year", "publisher", "url"],
  thesis: ["title", "author", "year", "publisher", "url"],
};

/** The boxes to show: those usual for the type, and any the record also has. */
export function formFields(type: string, held: Record<string, string>): [string, string][] {
  const usual = BY_TYPE[type] ?? Object.keys(LABELS);
  const also = Object.keys(LABELS).filter((name) => held[name] && !usual.includes(name));
  return [...usual, ...also].map((name) => [
    name,
    name === "journal" && type === "chapter" ? "Book title" : LABELS[name],
  ]);
}

/** One line to know a source by. */
export function describeSource({ key, fields }: SourceRecord): string {
  const authors = (fields.author ?? "").split(";").map((a) => a.trim().split(",")[0]);
  const who = authors.length > 2 ? `${authors[0]} et al.` : authors.join(" and ");
  const when = fields.year ? ` (${fields.year})` : "";
  return [who + when, fields.title ?? ""].filter((part) => part.trim()).join(". ") || key;
}
