import type { Glyph } from "./caret";
import type { Block, TableClip } from "./clipboard";

export interface DataField {
  from: number;
  to: number;
  path: string;
  /** The values it reads. */
  uses: string[];
}

export type ParamType = "text" | "number" | "boolean" | "date";

export interface Parameter {
  name: string;
  kind: ParamType;
  default: string;
}

export interface Rule {
  when: string;
  colour: string;
}

export interface Condition {
  from: number;
  to: number;
  when: string;
  preview: string;
}

export interface Watermark {
  text: string;
  when: string | null;
}

export interface Group {
  by: string;
  head: boolean;
  foot: boolean;
}

export interface Repeat {
  list: string;
  empty: string;
  groups: Group[];
  /** The caret's row, such as `row` or `head1`. */
  part: string | null;
}

export interface DataSetup {
  file: string;
  mark: boolean;
  parameters: Parameter[];
}

export interface DataInfo {
  file: string | null;
  text: string | null;
  fields: DataField[];
  setup: DataSetup | null;
  schema: string | null;
  problems: string[];
  conditions: Condition[];
  watermark: Watermark | null;
}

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

/** Lengths are in centimetres. `null` leaves Typst's own value. */
export interface PageSetup {
  paper: string;
  width: number | null;
  height: number | null;
  landscape: boolean;
  top: number | null;
  bottom: number | null;
  left: number | null;
  right: number | null;
  columns: number;
  gutter: number | null;
  fill: string | null;
  /** Numbering starts again at this section. */
  restart: boolean;
}

/** The content of a header or footer, as byte offsets into the source. */
export interface Region {
  name: string;
  from: number;
  to: number;
  /** The section that defines it. */
  section: number;
}

/** Margins are in centimetres, or `null` for Typst's own. */
export interface Margins {
  top: number | null;
  bottom: number | null;
  left: number | null;
  right: number | null;
}

export interface Headers {
  regions: Region[];
  /** One for each section. */
  sections: Margins[];
}

export type HeaderOp = { op: "set"; first: boolean; even: boolean } | { op: "remove" };

export interface OpenDocument {
  id: number;
  text: string;
  cursor: number | null;
  /** The other end of a selection that the last command made. */
  anchor: number | null;
  lineEnding: "\n" | "\r\n";
  outline: Heading[];
  properties: Properties;
  headers: Headers;
}

export interface Snapshot {
  tabs: Tab[];
  document: OpenDocument | null;
  recent: string[];
}

export interface Picture {
  path: string;
  width: string | null;
  height: string | null;
  border: string | null;
  borderColor: string | null;
  borderStyle: string | null;
  radius: string | null;
  fill: string | null;
  padding: string | null;
  above: string | null;
  below: string | null;
  alt: string | null;
  caption: string | null;
  label: string | null;
  align: string | null;
  inline: boolean;
}

/** A picture on a page, in points, and the source of its expression. */
export interface PlacedPicture {
  x: number;
  y: number;
  width: number;
  height: number;
  from: number;
  to: number;
  picture: Picture;
}

export type PictureOp = { op: "change"; at: number; picture: Picture } | { op: "remove"; at: number };

export interface Component {
  kind: "box" | "columns" | "divider" | "spacer" | "rectangle" | "square" | "circle" | "ellipse" | "line";
  width: string | null;
  height: string | null;
  inset: string | null;
  stroke: string | null;
  strokeColor: string | null;
  strokeStyle: string | null;
  radius: string | null;
  fill: string | null;
  above: string | null;
  below: string | null;
  gutter: string | null;
  angle: string | null;
  align: string | null;
  inline: boolean;
  widths: string[];
}

/** The component at the caret, and where its source starts. */
export interface ComponentState {
  from: number;
  component: Component;
}

export type ComponentOp =
  | { op: "insert"; at: number; name: string }
  | { op: "change"; at: number; component: Component }
  | { op: "remove"; at: number; keep: boolean };

/** A shape or divider on a page. */
export interface PlacedShape {
  x: number;
  y: number;
  width: number;
  height: number;
  from: number;
  to: number;
  shape: Component;
}

export interface Inline {
  kind: "link" | "badge" | "checkbox" | "radio" | "progress" | "status" | "rating";
  url: string | null;
  colour: string | null;
  width: string | null;
  checked: boolean;
  value: number;
  max: number;
}

/** The link, badge or indicator at the caret, and where its source starts. */
export interface InlineState {
  from: number;
  item: Inline;
}

export type InlineOp =
  | { op: "insert"; from: number; to: number; name: Inline["kind"]; url: string | null; text: string | null }
  | { op: "change"; at: number; item: Inline }
  | { op: "remove"; at: number; keep: boolean };

export interface PlacedMark {
  x: number;
  y: number;
  width: number;
  height: number;
  from: number;
  to: number;
  mark: Inline;
}

export interface Named {
  name: string;
  value: string;
}

/** Something on a page that is selected as a whole. */
export interface Code {
  kind: "qr" | "code128";
  /** The formula whose result is encoded. */
  value: string;
  /** Centimetres. */
  width: number;
  height: number;
}

export interface PlacedCode {
  x: number;
  y: number;
  width: number;
  height: number;
  from: number;
  to: number;
  code: Code;
}

export type Placed = PlacedPicture | PlacedShape | PlacedMark | PlacedCode;

/** A table cell on a page, in points, and the source inside its brackets. */
export interface PlacedCell {
  x: number;
  y: number;
  width: number;
  height: number;
  from: number;
  to: number;
  /** Where the table starts in the source. */
  table: number;
  row: number;
  column: number;
  rows: number;
  columns: number;
}

export interface TableState {
  rows: number;
  columns: number;
  row: number;
  column: number;
  headerRows: number;
  footerRows: number;
  repeatHeader: boolean;
  inList: boolean;
  merged: boolean;
  columnWidth: string;
  rowHeight: string;
  percent: number;
  /** Fill of every other body row. */
  band: string | null;
  /** The cell's own settings, `null` where it follows the table. */
  fill: string | null;
  align: string | null;
  vertical: string | null;
  padding: string | null;
  repeat: Repeat | null;
  repeatFooter: boolean;
  textWhen: Rule | null;
  fillWhen: Rule | null;
  hiddenWhen: string | null;
  hiddenRows: { row: number; when: string }[];
}

export interface Line {
  /** In points. */
  width: number;
  color: string;
  style: "solid" | "dashed" | "dotted";
}

export type Edge = "top" | "bottom" | "left" | "right" | "insideH" | "insideV";

/** A `null` line removes the edge. An edge left out is not touched. */
export type Edges = Partial<Record<Edge, Line | null>>;

export type TableLook = "grid" | "noBorders" | "shadedHeader";

export type TableOp =
  | { op: "when"; at: number; to: number; wholeRow: boolean; when: string | null; colour: string | null; fill: string | null; hide: boolean; file: string }
  | { op: "unhide"; at: number; row: number }
  | { op: "repeatFooter"; at: number; on: boolean }
  | { op: "rows"; at: number; list: string | null; groups: Group[]; empty: string; file: string }
  | { op: "paste"; at: number; to: number; clip: TableClip }
  | { op: "style"; at: number; to: number; fill?: string; align?: string; vertical?: string; padding?: string }
  | { op: "borders"; at: number; to: number; edges: Edges }
  | { op: "band"; at: number; color: string | null }
  | { op: "format"; at: number; to: number; format: FormatOp }
  | { op: "insert"; at: number; rows: number; columns: number; headerRows: number; footerRows: number; percent: number; look: TableLook }
  | { op: "insertRow"; at: number; below: boolean }
  | { op: "insertColumn"; at: number; right: boolean }
  | { op: "deleteRow" | "deleteColumn" | "delete" | "split" | "autoFit"; at: number }
  | { op: "header" | "footer" | "repeat"; at: number; on: boolean }
  | { op: "move"; at: number; to: "next" | "previous" | "down" }
  | { op: "merge" | "clear"; at: number; to: number }
  | { op: "size"; at: number; to: number; width: string | null; height: string | null }
  | { op: "distribute"; at: number; columns: boolean }
  | { op: "columns"; at: number; widths: number[] }
  | { op: "row"; at: number; row: number; height: number }
  | { op: "width"; at: number; percent: number };

export interface Page {
  cells: PlacedCell[];
  pictures: PlacedPicture[];
  shapes: PlacedShape[];
  marks: PlacedMark[];
  codes: PlacedCode[];
  width: number;
  height: number;
  hash: string;
  svg: string | null;
  glyphs: Glyph[];
  /** Which section the page belongs to, counting from zero. */
  section: number;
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

export type Styles = Record<string, string>;

export interface FontFamily {
  name: string;
  bundled: boolean;
}

export type FormatOp =
  | { op: "toggle"; style: string }
  | { op: "set"; style: string; value: string | null }
  | { op: "clear" }
  | { op: "case"; to: "upper" | "lower" | "title" };

export type ParagraphOp =
  | { op: "set"; style: string; value: string | null }
  | { op: "list"; kind: "bullet" | "number" }
  | { op: "level"; by: 1 | -1 }
  | { op: "number"; start: number | null };

export interface StyleInfo {
  id: string;
  name: string;
  level: number | null;
  basedOn: string | null;
  look: Styles;
  editable: boolean;
}

export type StyleOp =
  | { op: "apply"; id: string }
  | { op: "modify"; id: string; basedOn: string | null; look: Styles }
  | { op: "create"; name: string };

export interface Query {
  text: string;
  matchCase: boolean;
  wholeWord: boolean;
  regex: boolean;
}

export type Edit =
  | { kind: "insert"; at: number; text: string }
  | { kind: "replace"; from: number; to: number; text: string }
  | { kind: "paste"; from: number; to: number; blocks: Block[] }
  | { kind: "pageField"; at: number; count: boolean; format: string }
  | { kind: "backspace" | "delete" | "paragraph" | "lineBreak" | "pageBreak" | "sectionBreak"; at: number };
