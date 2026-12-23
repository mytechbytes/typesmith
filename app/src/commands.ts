import {
  AlignCenter, AlignJustify, AlignLeft, AlignRight, Bold, BookMarked, BookOpen, ClipboardPaste, ClipboardType, Columns2, Copy,
  Eye, FileCode, FileDown, FilePlus, FileText, FolderOpen, Heading, HelpCircle, Image, Italic, Link, List,
  ListOrdered, MessageSquare, PanelTop, Printer, Redo2, RotateCcw, Ruler, Save, SaveAll, Scissors, Search,
  Settings2, Sigma, SpellCheck, SquareSplitVertical, SunMoon, Table, TableOfContents, Underline, Undo2, X,
  type LucideIcon,
} from "lucide-react";

export interface Command {
  label: string;
  icon: LucideIcon;
  /** Shown in the tooltip. `Mod` is ⌘ or Ctrl. */
  keys?: string;
  help: string;
  /** Delivery phase of a command that is not built yet. */
  later?: number;
  /** Needs an open document. */
  needsDocument?: boolean;
}

const doc = true;

export const commands: Record<string, Command> = {
  new: { label: "New", icon: FilePlus, keys: "Mod+N", help: "Create a blank document" },
  open: { label: "Open", icon: FolderOpen, keys: "Mod+O", help: "Open a document from disk" },
  save: { label: "Save", icon: Save, keys: "Mod+S", help: "Save this document", needsDocument: doc },
  saveAs: { label: "Save As", icon: FileText, keys: "Mod+Shift+S", help: "Save under another name", needsDocument: doc },
  saveAll: { label: "Save All", icon: SaveAll, help: "Save every changed document", needsDocument: doc },
  exportPdf: { label: "Export PDF", icon: FileDown, keys: "Mod+E", help: "Export a PDF copy", needsDocument: doc },
  properties: { label: "Properties", icon: Settings2, help: "Edit the document title and author", needsDocument: doc },
  close: { label: "Close", icon: X, keys: "Mod+W", help: "Close this document", needsDocument: doc },
  undo: { label: "Undo", icon: Undo2, keys: "Mod+Z", help: "Undo the last change", needsDocument: doc },
  redo: { label: "Redo", icon: Redo2, keys: "Mod+Shift+Z", help: "Redo the last change", needsDocument: doc },
  design: { label: "Design", icon: Eye, keys: "Mod+1", help: "Edit on the page" },
  source: { label: "Source", icon: FileCode, keys: "Mod+2", help: "Edit the Typst source" },
  ribbon: { label: "Ribbon", icon: PanelTop, help: "Collapse or expand the ribbon" },
  theme: { label: "Theme", icon: SunMoon, help: "Switch light or dark" },
  "panel:structure": { label: "Structure", icon: TableOfContents, help: "Show or hide Document Structure" },
  "panel:diagnostics": { label: "Diagnostics", icon: SpellCheck, help: "Show or hide Diagnostics" },
  "panel:properties": { label: "Properties", icon: Settings2, help: "Show or hide Properties" },
  resetLayout: { label: "Reset Layout", icon: RotateCcw, help: "Restore the default panels" },

  print: { label: "Print", icon: Printer, help: "Print the document", later: 7 },
  templates: { label: "Templates", icon: BookMarked, help: "Create from a template", later: 6 },
  publish: { label: "Publish", icon: FileDown, help: "Publish to TypeSmith Server", later: 8 },
  cut: { label: "Cut", icon: Scissors, keys: "Mod+X", help: "Cut the selection", needsDocument: doc },
  copy: { label: "Copy", icon: Copy, keys: "Mod+C", help: "Copy the selection", needsDocument: doc },
  paste: { label: "Paste", icon: ClipboardPaste, keys: "Mod+V", help: "Paste with formatting", needsDocument: doc },
  pasteText: { label: "Paste Text", icon: ClipboardType, keys: "Mod+Shift+V", help: "Paste without formatting", needsDocument: doc },
  bold: { label: "Bold", icon: Bold, help: "Bold text", later: 2 },
  italic: { label: "Italic", icon: Italic, help: "Italic text", later: 2 },
  underline: { label: "Underline", icon: Underline, help: "Underline text", later: 2 },
  alignLeft: { label: "Left", icon: AlignLeft, help: "Align left", later: 2 },
  alignCenter: { label: "Centre", icon: AlignCenter, help: "Centre", later: 2 },
  alignRight: { label: "Right", icon: AlignRight, help: "Align right", later: 2 },
  justify: { label: "Justify", icon: AlignJustify, help: "Justify", later: 2 },
  bullets: { label: "Bullets", icon: List, help: "Bulleted list", later: 2 },
  numbers: { label: "Numbering", icon: ListOrdered, help: "Numbered list", later: 2 },
  heading: { label: "Styles", icon: Heading, help: "Apply a style", later: 2 },
  find: { label: "Find", icon: Search, help: "Find and replace in Design", later: 2 },
  table: { label: "Table", icon: Table, help: "Insert a table", later: 4 },
  picture: { label: "Picture", icon: Image, help: "Insert a picture", later: 3 },
  link: { label: "Link", icon: Link, help: "Insert a link", later: 3 },
  equation: { label: "Equation", icon: Sigma, help: "Insert an equation", later: 3 },
  pageSetup: { label: "Page Setup", icon: Ruler, help: "Paper, orientation and margins", later: 3 },
  columns: { label: "Columns", icon: Columns2, help: "Page columns", later: 3 },
  breaks: { label: "Breaks", icon: SquareSplitVertical, help: "Page and section breaks", later: 3 },
  contents: { label: "Contents", icon: TableOfContents, help: "Table of contents", later: 7 },
  footnote: { label: "Footnote", icon: BookOpen, help: "Insert a footnote", later: 7 },
  comment: { label: "Comment", icon: MessageSquare, help: "Comment on the selection", later: 7 },
  help: { label: "Getting Started", icon: HelpCircle, help: "Guides and shortcuts", later: 7 },
};

export interface Group {
  name: string;
  items: string[];
}

export const ribbon: Record<string, Group[]> = {
  File: [
    { name: "Document", items: ["new", "open", "save", "saveAs", "saveAll", "close"] },
    { name: "Output", items: ["exportPdf", "print", "publish"] },
    { name: "More", items: ["properties", "templates"] },
  ],
  Home: [
    { name: "Undo", items: ["undo", "redo"] },
    { name: "Clipboard", items: ["paste", "pasteText", "cut", "copy"] },
    { name: "Font", items: ["bold", "italic", "underline"] },
    { name: "Paragraph", items: ["alignLeft", "alignCenter", "alignRight", "justify", "bullets", "numbers"] },
    { name: "Editing", items: ["heading", "find"] },
  ],
  Insert: [{ name: "Insert", items: ["table", "picture", "link", "equation"] }],
  Layout: [{ name: "Page", items: ["pageSetup", "columns", "breaks"] }],
  References: [{ name: "References", items: ["contents", "footnote"] }],
  Review: [{ name: "Review", items: ["comment"] }],
  View: [
    { name: "Views", items: ["design", "source"] },
    { name: "Appearance", items: ["ribbon", "theme"] },
  ],
  Window: [
    { name: "Panels", items: ["panel:structure", "panel:diagnostics", "panel:properties"] },
    { name: "Layout", items: ["resetLayout"] },
  ],
  Help: [{ name: "Help", items: ["help"] }],
};
