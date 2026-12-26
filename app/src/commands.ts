import {
  Database,
  Volume2,
  Eraser,
  Magnet,
  Grid3x3,
  Maximize,
  FileSearch,
  BookOpenText,
  Highlighter,
  ChevronDown,
  ChevronUp,
  Braces,
  Hash, PanelBottom, SeparatorHorizontal,
  BookMarked, PanelLeft, BookOpen, ClipboardPaste, ClipboardType, Columns2, Copy,
  Eye, FileCode, FileDown, FilePlus, FileText, FolderOpen, HelpCircle, Image, Link,    ListChecks, MessageSquare, MessagesSquare, PencilLine, PanelTop, Printer, Redo2, RotateCcw, Ruler, Save, SaveAll, Scissors, Search,
  Settings2, Sigma, SpellCheck, SquareSplitVertical, Omega, Smile, Tag, SquareCheck, CircleDot, Gauge, Dot, Star, SquareDashed, CreditCard, Circle, CircleDashed, Slash, SunMoon, Table, TableOfContents, Undo2, X,
  type LucideIcon, Square, RectangleHorizontal, Columns3, Minus, StretchVertical, QrCode, Barcode, LayoutTemplate, Package,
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
  exportPdf: { label: "Export", icon: FileDown, keys: "Mod+E", help: "Export as PDF, PDF/A, PNG, JPEG, SVG or ZIP", needsDocument: doc },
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
  "panel:data": { label: "Data", icon: Braces, help: "Show or hide sample data and fields" },
  "panel:code": { label: "Code", icon: Braces, help: "Show or hide the document's rules, variables and code" },
  resetLayout: { label: "Reset Layout", icon: RotateCcw, help: "Restore the default panels" },

  print: { label: "Print", icon: Printer, keys: "Mod+P", help: "Print the document from your PDF viewer", needsDocument: doc },
  templates: { label: "Templates", icon: BookMarked, help: "Create from a template", later: 6 },
  connections: { label: "Connections", icon: Database, help: "Saved connections to JSON, CSV, web and database data" },
  exportReport: { label: "Report File", icon: Package, help: "Export the document, its data settings and connection as one .tsreport file", needsDocument: doc },
  publish: { label: "Publish", icon: FileDown, help: "Publish to TypeSmith Server", needsDocument: doc },
  cut: { label: "Cut", icon: Scissors, keys: "Mod+X", help: "Cut the selection", needsDocument: doc },
  copy: { label: "Copy", icon: Copy, keys: "Mod+C", help: "Copy the selection", needsDocument: doc },
  paste: { label: "Paste", icon: ClipboardPaste, keys: "Mod+V", help: "Paste with formatting", needsDocument: doc },
  pasteText: { label: "Paste Text", icon: ClipboardType, keys: "Mod+Shift+V", help: "Paste without formatting", needsDocument: doc },
  find: { label: "Find", icon: Search, keys: "Mod+F", help: "Find and replace", needsDocument: doc },
  table: { label: "Table", icon: Table, help: "Insert a table", needsDocument: doc },
  qrCode: { label: "QR code", icon: QrCode, help: "Insert a QR code; the document is saved first", needsDocument: doc },
  barcode: { label: "Barcode", icon: Barcode, help: "Insert a Code 128 barcode; the document is saved first", needsDocument: doc },
  fromTemplate: { label: "From template", icon: LayoutTemplate, help: "Start a new document from a template" },
  picture: { label: "Picture", icon: Image, help: "Insert a picture", needsDocument: doc },
  container: { label: "Container", icon: SquareDashed, help: "A bordered box for text", needsDocument: doc },
  card: { label: "Card", icon: CreditCard, help: "A shaded box with rounded corners", needsDocument: doc },
  columnsBlock: { label: "Columns", icon: Columns3, help: "Blocks of text side by side", needsDocument: doc },
  divider: { label: "Divider", icon: Minus, help: "A line across the page", needsDocument: doc },
  spacer: { label: "Spacer", icon: StretchVertical, help: "Empty space", needsDocument: doc },
  rectangle: { label: "Rectangle", icon: RectangleHorizontal, help: "Insert a rectangle", needsDocument: doc },
  square: { label: "Square", icon: Square, help: "Insert a square", needsDocument: doc },
  circle: { label: "Circle", icon: Circle, help: "Insert a circle", needsDocument: doc },
  ellipse: { label: "Ellipse", icon: CircleDashed, help: "Insert an ellipse", needsDocument: doc },
  lineShape: { label: "Line", icon: Slash, help: "Insert a line", needsDocument: doc },
  link: { label: "Link", icon: Link, help: "Insert a link", needsDocument: doc },
  symbol: { label: "Symbol", icon: Omega, help: "Insert a symbol", needsDocument: doc },
  emoji: { label: "Emoji", icon: Smile, help: "Insert an emoji", needsDocument: doc },
  badge: { label: "Badge", icon: Tag, help: "A short label on a coloured background", needsDocument: doc },
  checkbox: { label: "Checkbox", icon: SquareCheck, help: "Insert a checkbox", needsDocument: doc },
  radio: { label: "Radio Button", icon: CircleDot, help: "Insert a radio button", needsDocument: doc },
  progress: { label: "Progress", icon: Gauge, help: "Insert a progress bar", needsDocument: doc },
  status: { label: "Status Dot", icon: Dot, help: "Insert a coloured dot", needsDocument: doc },
  rating: { label: "Rating", icon: Star, help: "Insert a star rating", needsDocument: doc },
  equation: { label: "Equation", icon: Sigma, help: "Insert an equation", later: 3 },
  pageSetup: { label: "Page Setup", icon: Ruler, help: "Paper, orientation and margins", needsDocument: doc },
  columns: { label: "Columns", icon: Columns2, help: "Page columns", needsDocument: doc },
  breaks: { label: "Page Break", icon: SquareSplitVertical, keys: "Mod+Enter", help: "Start a new page", needsDocument: doc },
  header: { label: "Header", icon: PanelTop, help: "Edit the header", needsDocument: doc },
  footer: { label: "Footer", icon: PanelBottom, help: "Edit the footer", needsDocument: doc },
  pageNumber: { label: "Page Number", icon: Hash, help: "Number the pages", needsDocument: doc },
  sectionBreak: { label: "Section Break", icon: SeparatorHorizontal, help: "Start a section with its own page settings", needsDocument: doc },
  contents: { label: "Contents", icon: TableOfContents, help: "Insert a table of contents", needsDocument: doc },
  footnote: { label: "Footnote", icon: BookOpen, help: "Insert a footnote", needsDocument: doc },
  endnote: { label: "Endnote", icon: BookOpen, help: "Insert a note listed at the end", needsDocument: doc },
  "panel:sources": { label: "Citations", icon: BookMarked, help: "Sources and citations" },
  "panel:references": { label: "Manage", icon: PanelLeft, help: "Show or hide contents and notes" },
  comment: { label: "Comment", icon: MessageSquare, help: "Comment on the selection", needsDocument: doc },
  "panel:comments": { label: "All Comments", icon: MessagesSquare, help: "Read, answer and resolve comments" },
  cleanCopy: { label: "Clean Copy", icon: FileDown, help: "Save a copy without comments or tracked changes", needsDocument: doc },
  track: { label: "Track Changes", icon: PencilLine, help: "Record text that is added or deleted", needsDocument: doc },
  "panel:changes": { label: "All Changes", icon: ListChecks, help: "Accept or reject changes" },
  previousComment: { label: "Previous", icon: ChevronUp, help: "Go to the comment before", needsDocument: doc },
  nextComment: { label: "Next", icon: ChevronDown, help: "Go to the comment after", needsDocument: doc },
  markup: { label: "Show Markup", icon: Highlighter, help: "Show or hide comment and change marks on the page" },
  viewing: { label: "Viewing", icon: Eye, help: "Read without being able to change the document" },
  reading: { label: "Reading", icon: BookOpenText, help: "Read the pages with nothing else on screen", needsDocument: doc },
  printPreview: { label: "Print Preview", icon: FileSearch, help: "Look over whole pages as they will print", needsDocument: doc },
  fitPage: { label: "Fit Page", icon: Maximize, help: "Show a whole page", needsDocument: doc },
  pagesAcross: { label: "Side by Side", icon: Columns3, help: "Show pages next to each other" },
  rulers: { label: "Rulers", icon: Ruler, help: "Show or hide the rulers" },
  grid: { label: "Grid", icon: Grid3x3, help: "Show or hide the grid" },
  snap: { label: "Snap", icon: Magnet, help: "Settle drags on the grid and guides" },
  clearGuides: { label: "Clear Guides", icon: Eraser, help: "Remove every guide of this document", needsDocument: doc },
  readAloud: { label: "Read Aloud", icon: Volume2, help: "Read the selection or the document aloud", needsDocument: doc },
  "panel:proof": { label: "Check Document", icon: SpellCheck, help: "Check spelling, grammar and accessibility" },
  help: { label: "Getting Started", icon: HelpCircle, help: "Guides and shortcuts" },
};

export interface Group {
  name: string;
  items: string[];
}

export const ribbon: Record<string, Group[]> = {
  File: [
    { name: "Document", items: ["new", "fromTemplate", "open", "save", "saveAs", "saveAll", "close"] },
    { name: "Output", items: ["exportPdf", "print", "exportReport", "publish", "connections"] },
    { name: "More", items: ["properties", "templates"] },
  ],
  Home: [
    { name: "Undo", items: ["undo", "redo"] },
    { name: "Clipboard", items: ["paste", "pasteText", "cut", "copy"] },
    // Filled with its own controls.
    { name: "Font", items: [] },
    { name: "Paragraph", items: [] },
    { name: "Styles", items: [] },
    { name: "Editing", items: ["find"] },
  ],
  Insert: [{ name: "Insert", items: ["table", "picture", "link", "symbol", "emoji", "equation"] },
    { name: "Codes", items: ["qrCode", "barcode"] },
    { name: "Indicators", items: ["badge", "checkbox", "radio", "progress", "status", "rating"] },
    { name: "Layout", items: ["container", "card", "columnsBlock", "divider", "spacer"] },
    { name: "Shapes", items: ["rectangle", "square", "circle", "ellipse", "lineShape"] },
    { name: "Header and footer", items: ["header", "footer", "pageNumber"] },
  ],
  Layout: [
    { name: "Indent and spacing", items: [] },
    { name: "Page", items: ["pageSetup", "columns", "breaks", "sectionBreak"] },
  ],
  References: [{ name: "References", items: ["contents", "footnote", "endnote", "panel:references", "panel:sources"] }],
  Review: [
    { name: "Comments", items: ["comment", "panel:comments", "previousComment", "nextComment", "cleanCopy"] },
    { name: "Changes", items: ["track", "panel:changes"] },
    { name: "Check", items: ["panel:proof", "readAloud"] },
    { name: "Mode", items: ["markup", "viewing"] },
  ],
  View: [
    { name: "Views", items: ["design", "source", "reading", "printPreview"] },
    { name: "Pages", items: ["fitPage", "pagesAcross", "panel:structure"] },
    { name: "Show", items: ["rulers", "grid", "snap", "clearGuides"] },
    { name: "Appearance", items: ["ribbon", "theme"] },
    { name: "Code", items: ["panel:code"] },
  ],
  Window: [
    { name: "Panels", items: ["panel:structure", "panel:diagnostics", "panel:properties", "panel:data", "panel:code", "panel:references", "panel:sources"] },
    { name: "Layout", items: ["resetLayout"] },
  ],
  Help: [{ name: "Help", items: ["help"] }],
};
