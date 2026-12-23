import type { Glyph } from "./caret";
import type { Block } from "./clipboard";

export interface Tab {
  id: number;
  name: string;
  path: string | null;
  dirty: boolean;
}

export interface Heading {
  level: number;
  title: string;
  offset: number;
}

export interface Properties {
  title: string | null;
  author: string | null;
}

export interface OpenDocument {
  id: number;
  text: string;
  cursor: number | null;
  lineEnding: "\n" | "\r\n";
  outline: Heading[];
  properties: Properties;
}

export interface Snapshot {
  tabs: Tab[];
  document: OpenDocument | null;
  recent: string[];
}

export interface Page {
  width: number;
  height: number;
  hash: string;
  svg: string | null;
  glyphs: Glyph[];
}

export interface Diagnostic {
  error: boolean;
  message: string;
  hints: string[];
  file: string | null;
  context: string | null;
  line: number | null;
  column: number | null;
}

export type Edit =
  | { kind: "insert"; at: number; text: string }
  | { kind: "replace"; from: number; to: number; text: string }
  | { kind: "paste"; from: number; to: number; blocks: Block[] }
  | { kind: "backspace" | "delete" | "paragraph" | "lineBreak"; at: number };
