import { PackageBar } from "./PackageBar";
import { TemplateDialog } from "./TemplateDialog";
import { PartDialog } from "./PartDialog";
import { BlocksDialog } from "./BlocksDialog";
import { CodePanel } from "./CodePanel";
import { ReferencesPanel } from "./ReferencesPanel";
import { SourcesPanel } from "./SourcesPanel";
import { CommentsPanel } from "./CommentsPanel";
import { ChangesPanel } from "./ChangesPanel";
import { NOT_TRACKED, type Tracking } from "./changes";
import { ProofPanel } from "./ProofPanel";
import { countDetail, countText, findingKey, parseWords, type Fix, type Report, type WordCounts } from "./proofing";
import { authors, bySomeone, nextComment, today, type Comment } from "./comments";
import { refused, VIEWING } from "./modes";
import { NO_SOURCES, type SourcesInfo } from "./sources";
import { NONE, captionAt, type Contents, type References } from "./references";
import type { CodeItem } from "./script";
import { TemplateSettings } from "./TemplateSettings";
import type { Settings } from "./settings";
import { invoke as send } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Minus, Plus, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent as ReactMouseEvent } from "react";
import type {
  DataInfo, Diagnostic, Edit, FontFamily, FormatOp, Page, PageSetup, PictureOp, Code, Inline, InlineState, Component, Placed, ComponentState, HeaderOp, Headers, ParagraphOp, Query, Snapshot, StyleInfo, StyleOp, Styles, TableState } from "./api";
import { fromHtml, type Block, cellsToPaste, type TableClip } from "./clipboard";
import { everything, wordAt, type Range } from "./selection";
import { FindBar } from "./FindBar";
import { FontControls, stepSize } from "./FontControls";
import { StyleControls } from "./StyleControls";
import { PageSetupDialog } from "./PageSetupDialog";
import { HeaderBar } from "./HeaderBar";
import { Inspector } from "./Inspector";
import { LinkDialog, SymbolPicker } from "./Pickers";
import { TableDialog, type NewTable } from "./TableDialog";
import { TableBar, type TableAction } from "./TableSettings";
import { cellOf, scopeCells, type Scope } from "./tables";
import { PictureBar } from "./PictureBar";
import { CM, dragged, escapeMarkup, plainText, reshaped, resized, withPictures } from "./pictures";
import { Field } from "./fields";
import { band, editable, kindOf, marginAt, margins, regionAt, sheetFor, shownOn, type Kind } from "./header";
import { caretAt, hit } from "./caret";
import { ParagraphControls, ParagraphLayout } from "./ParagraphControls";
import { DesignView, SCALE } from "./DesignView";
import { atLine, fromEditor } from "./offsets";
import { Diagnostics, PropertyForm, Structure } from "./PanelContent";
import { DataPanel } from "./DataPanel";
import { conditionFields, inRow, lists, parseData } from "./data";
import { DockColumn, FloatingPanels } from "./Panels";
import { TopBar } from "./TopBar";
import { WindowRail } from "./WindowRail";
import { change, clamp, defaultLayout, parseLayout, type Layout, type PanelId } from "./layout";
import { Ribbon } from "./Ribbon";
import { SourceView } from "./SourceView";
import { Reader } from "./Reader";
import { CommandSearch } from "./CommandSearch";
import { ExportDialog, type ExportChoice } from "./ExportDialog";
import { PublishDialog } from "./PublishDialog";
import { ConnectionsDialog } from "./ConnectionsDialog";
import { ConnectionData } from "./ConnectionData";
import { ExportReportDialog } from "./ExportReportDialog";
import { HelpDialog } from "./HelpDialog";
import type { Entry } from "./search";
import { hush, speak } from "./speech";
import { RulerFrame } from "./RulerFrame";
import { CM as RULER_CM, GRID_STEPS, NO_GUIDES, parseGuides, snap as settle, type Axis, type Guides, type Marker } from "./rulers";
import { fitPage, type Presentation } from "./views";

const stored = (key: string, fallback: string) => localStorage.getItem(key) ?? fallback;

const NO_HEADERS: Headers = { regions: [], sections: [] };

/** A control of a ribbon group, by its label or the words beside it. */
function findControl(group: string, name: string): HTMLElement | null {
  const within = window.document.querySelector(`.ribbon [data-group="${group}"]`);
  if (!within) return null;
  const labelled = within.querySelector<HTMLElement>(`[aria-label="${name}"]`);
  if (labelled) return labelled;
  const starts = (element: Element) => element.textContent?.trim().startsWith(name);
  const button = [...within.querySelectorAll("button")].find(starts);
  const label = [...within.querySelectorAll("label")].find((l) => starts(l));
  return button ?? label?.querySelector<HTMLElement>("input, select") ?? null;
}

/** Every request to the program passes here, where viewing mode holds changes back. */
let viewingNow = false;
function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return refused(command, viewingNow) ? Promise.reject(VIEWING) : send<T>(command, args);
}

export function App() {
  const [snapshot, setSnapshot] = useState<Snapshot>({ tabs: [], document: null, recent: [] });
  const [rendered, setRendered] = useState<{ id: number; pages: Page[] }>({ id: 0, pages: [] });
  const [diagnostics, setDiagnostics] = useState<Diagnostic[]>([]);
  const [cursor, setCursor] = useState(0);
  const [anchor, setAnchor] = useState<number | null>(null);
  /** The selection, for callbacks that outlive a render. */
  const selection = useRef<number | null>(null);
  const [revision, setRevision] = useState(0);
  const [view, setView] = useState<"design" | "source">("design");
  const [notice, setNotice] = useState("");
  const [fonts, setFonts] = useState<FontFamily[]>([]);
  const [styles, setStyles] = useState<Styles>({});
  const [paragraph, setParagraph] = useState<Styles>({});
  const [symbols, setSymbols] = useState(false);
  const [author, setAuthor] = useState(() => stored("author", ""));
  const [activeComment, setActiveComment] = useState<number | null>(null);
  const [newComment, setNewComment] = useState(0);
  const [tracked, setTracked] = useState<Tracking>(NOT_TRACKED);
  const [activeChange, setActiveChange] = useState<number | null>(null);
  const [dialect, setDialect] = useState(() => stored("dialect", "british"));
  const [dictionary, setDictionary] = useState(() => parseWords(localStorage.getItem("dictionary")));
  const [ignored, setIgnored] = useState<Set<string>>(() => new Set());
  const [report, setReport] = useState<{ id: number; found: Report } | null>(null);
  const [wordCounts, setWordCounts] = useState<WordCounts | null>(null);
  const [showMarkup, setShowMarkup] = useState(() => stored("markup", "") !== "hidden");
  const [viewing, setViewing] = useState(false);
  const [presenting, setPresenting] = useState<Presentation | null>(null);
  const [sideBySide, setSideBySide] = useState(() => stored("pages", "") === "across");
  const [rulers, setRulers] = useState(() => stored("rulers", "") === "shown");
  const [grid, setGrid] = useState(() => stored("grid", "") === "shown");
  const [gridStep, setGridStep] = useState(() => Number(stored("gridStep", "0.5")) || 0.5);
  const [snapping, setSnapping] = useState(() => stored("snap", "") !== "off");
  const [allGuides, setAllGuides] = useState(() => parseGuides(localStorage.getItem("guides")));
  const [speaking, setSpeaking] = useState(false);
  const [tab, setTab] = useState("Home");
  const searchBox = useRef<HTMLInputElement>(null);
  /** A ribbon control waiting for its tab to be shown. */
  const [asked, setAsked] = useState<{ group: string; control: string } | null>(null);
  const readAloud = useRef(() => {});
  // Nothing is edited while only the pages are on screen.
  viewingNow = viewing || presenting !== null;
  /** Whose comments and changes are shown; "" is everyone. */
  const [from, setFrom] = useState("");
  const clearing = useRef(() => {});
  const stepping = useRef((_forward: boolean) => {});
  /** For callbacks that outlive a render. */
  const review = useRef({ author: "", tracked: NOT_TRACKED });
  review.current = { author, tracked };
  const reviewer = () => ({ author: review.current.author.trim(), date: today() });
  const [styleList, setStyleList] = useState<StyleInfo[]>([]);
  const [finding, setFinding] = useState(false);
  const [setup, setSetup] = useState<{ section: number; setup: PageSetup } | null>(null);
  const [refresh, setRefresh] = useState<number | null>(null);
  const [zoom, setZoom] = useState(() => clamp(Number(stored("zoom", "100")) || 100, 25, 400));
  const [ribbonClosed, setRibbonClosed] = useState(() => stored("ribbon", "") === "closed");
  const [theme, setTheme] = useState(() => stored("theme", ""));
  const [layout, setLayout] = useState<Layout>(() => parseLayout(localStorage.getItem("layout")));

  const document = snapshot.document;
  /** The latest state, for callbacks that outlive a render. */
  const open = useRef(document);
  const cursors = useRef(new Map<number, number>());
  /** Documents whose cursor must move onto editable text after the next layout. */
  const snap = useRef(new Set<number>());
  const pictures = useRef(new Map<string, string>());
  const queue = useRef(Promise.resolve());
  const rendering = useRef(false);
  const wanted = useRef<number | null>(null);
  /** Source edits not yet sent. The editor is ahead of the document until then. */
  const typing = useRef(0);

  const id = document?.id ?? 0;
  const source = useMemo(() => new TextEncoder().encode(document?.text), [document?.text]);
  const laid = useMemo(() => (rendered.id === id ? withPictures(rendered.pages) : []), [rendered, id]);
  const headers = document?.headers ?? NO_HEADERS;
  /** The page a header or footer was opened on. */
  const [sheet, setSheet] = useState(0);
  const region = view === "design" ? regionAt(headers.regions, cursor) : undefined;
  const editing = region ? sheetFor(laid, headers.regions, region, sheet) : 0;
  const page = useRef(0);
  page.current = editing;
  /** The page the caret is on, for commands from the menu. */
  const caretPage = useRef(0);
  const pages = useMemo(() => editable(laid, headers, region, editing), [laid, headers, region, editing]);
  const shown = useRef<Page[]>([]);
  shown.current = pages;
  const failed = diagnostics.filter((d) => d.error).length;

  const select = useCallback((other: number | null, offset: number) => {
    if (open.current) cursors.current.set(open.current.id, offset);
    selection.current = other;
    setAnchor(other);
    setCursor(offset);
  }, []);
  const place = useCallback((offset: number) => select(null, offset), [select]);

  const fragment = useCallback(
    (range: Range) => invoke<Block[]>("fragment", { id: open.current?.id ?? 0, ...range }),
    [],
  );

  /** Packages the open document needs that are not installed. */
  const [missing, setMissing] = useState<string[]>([]);
  const [downloading, setDownloading] = useState(false);

  /** Lays out the open document. Requests made meanwhile are merged. */
  const render = useCallback(
    async (since: number) => {
      wanted.current ??= since;
      if (rendering.current) return;
      rendering.current = true;
      while (wanted.current !== null) {
        const started = wanted.current;
        wanted.current = null;
        const target = open.current?.id;
        if (!target) break;
        const output = await invoke<{ pages: Page[] | null; diagnostics: Diagnostic[] }>("render", {
          id: target,
          known: [...pictures.current.keys()],
        }).catch(() => null);
        // The user may have switched documents while this one was laid out.
        if (!output || open.current?.id !== target) continue;
        setDiagnostics(output.diagnostics);
        const needed = output.pages ? [] : await invoke<string[]>("missing_packages", { id: target }).catch(() => []);
        if (open.current?.id !== target) continue;
        setMissing(needed);
        if (!output.pages) continue;
        const next = new Map<string, string>();
        const decoded: Promise<unknown>[] = [];
        for (const page of output.pages) {
          let url = pictures.current.get(page.hash) ?? next.get(page.hash);
          if (!url) {
            url = URL.createObjectURL(new Blob([page.svg!], { type: "image/svg+xml" }));
            const image = new Image();
            image.src = url;
            decoded.push(image.decode());
          }
          next.set(page.hash, url);
        }
        await Promise.allSettled(decoded);
        for (const [hash, url] of pictures.current) if (!next.has(hash)) URL.revokeObjectURL(url);
        pictures.current = next;
        setRendered({ id: target, pages: output.pages });
        if (snap.current.delete(target)) {
          const body = editable(output.pages, open.current!.headers, undefined, 0);
          const offsets = body.flatMap((p) => p.glyphs.flatMap((g) => [g.start, g.end]));
          const from = cursors.current.get(target) ?? 0;
          // A document without editable text takes new typing at its end.
          place(
            offsets.length
              ? offsets.reduce((a, b) => (Math.abs(b - from) < Math.abs(a - from) ? b : a))
              : new TextEncoder().encode(open.current!.text).length,
          );
        }
        requestAnimationFrame(() => {
          const ms = Math.round(performance.now() - started);
          setRefresh(ms);
          void invoke("report_refresh", { ms, pages: output.pages!.length });
        });
      }
      rendering.current = false;
    },
    [place],
  );

  const accept = useCallback(
    (next: Snapshot, fromEditorView: boolean, since: number) => {
      const before = open.current;
      const now = next.document;
      open.current = now;
      setSnapshot(next);
      setNotice("");
      if (!now) {
        setDiagnostics([]);
        return;
      }
      if (now.cursor !== null) cursors.current.set(now.id, now.cursor);
      if (!cursors.current.has(now.id)) {
        cursors.current.set(now.id, 0);
        snap.current.add(now.id);
      }
      setCursor(cursors.current.get(now.id)!);
      const switched = before?.id !== now.id;
      // Offsets of a selection do not outlive the text they were made in.
      if (switched || before?.text !== now.text) {
        selection.current = null;
        setAnchor(null);
      }
      // A command that reshapes the selection says where it went.
      if (now.anchor !== null) {
        selection.current = now.anchor;
        setAnchor(now.anchor);
      }
      if (switched) {
        setDiagnostics([]);
        setMissing([]);
      }
      if (!fromEditorView && typing.current === 0) setRevision((r) => r + 1);
      if (switched || before?.text !== now.text) void render(since);
    },
    [render],
  );

  /** Runs document commands one at a time, so each sees the latest state. */
  const run = useCallback(
    (command: () => Promise<Snapshot | void>, fromEditorView = false) => {
      const since = performance.now();
      queue.current = queue.current.then(async () => {
        try {
          const next = await command();
          if (fromEditorView) typing.current -= 1;
          if (next) accept(next, fromEditorView, since);
        } catch (error) {
          if (fromEditorView) typing.current -= 1;
          // A failed command may still have opened or closed something.
          accept(await invoke<Snapshot>("state"), false, since);
          // Accepting a state clears the notice, so the error goes up after it.
          setNotice(String(error));
        }
      })
      // A failure here must not stop later commands from running.
      .catch((error) => setNotice(String(error)));
    },
    [accept],
  );

  const call = useCallback(
    (command: string, args: Record<string, unknown> = {}) => run(() => invoke<Snapshot>(command, args)),
    [run],
  );

  const onDocument = useCallback(
    (command: string, args: Record<string, unknown> = {}) =>
      run(async () => (open.current ? invoke<Snapshot>(command, { id: open.current.id, ...args }) : undefined)),
    [run],
  );

  const edit = useCallback(
    (make: (at: number, selected: Range | null) => Edit) =>
      run(async () => {
        const target = open.current;
        if (!target) return;
        const at = cursors.current.get(target.id)!;
        const other = selection.current;
        const selected = other === null || other === at ? null : { from: Math.min(at, other), to: Math.max(at, other) };
        return invoke<Snapshot>("apply", { id: target.id, edit: make(at, selected), by: reviewer() });
      }),
    [run],
  );

  const panel = useCallback(
    (name: PanelId, visible?: boolean) =>
      setLayout((l) => change(l, name, { visible: visible ?? !l.panels[name].visible, minimized: false })),
    [],
  );

  /** Set once the table commands exist. */
  const pasteCells = useRef<(html: string, text: string) => boolean>(() => false);
  const copyCells = useCallback(
    (at: number, to: number) => invoke<TableClip | null>("copy_cells", { id: open.current?.id ?? 0, at, to }),
    [],
  );

  const pasteFromClipboard = useCallback(
    async (plain: boolean) => {
      try {
        let blocks: Block[] = [];
        let text = "";
        let html = "";
        if (plain) text = await navigator.clipboard.readText();
        else {
          for (const item of await navigator.clipboard.read()) {
            if (item.types.includes("text/html")) html = await (await item.getType("text/html")).text();
            if (item.types.includes("text/plain")) text = await (await item.getType("text/plain")).text();
          }
        }
        if (!plain && pasteCells.current(html, text)) return;
        if (html) blocks = fromHtml(html);
        if (!blocks.length && !text) return;
        edit((at, range) => {
          const target = range ?? { from: at, to: at };
          return blocks.length ? { kind: "paste", ...target, blocks } : { kind: "replace", ...target, text };
        });
      } catch {
        setNotice("The clipboard could not be read. Use the keyboard shortcut instead.");
      }
    },
    [edit],
  );

  /** What formatting applies to: the selection, or else the word at the caret. */
  const formatted = useRef<() => Range | null>(() => null);
  formatted.current = () => {
    if (anchor !== null && anchor !== cursor) return { from: Math.min(anchor, cursor), to: Math.max(anchor, cursor) };
    const word = wordAt(pages, source, cursor);
    return word.from < word.to ? word : null;
  };
  /** The size of the text on the page where formatting applies. */
  const pageSize = () => {
    const at = formatted.current()?.from ?? cursor;
    const glyphs = pages.flatMap((p) => p.glyphs);
    // At the end of a line the text before the caret gives the size.
    return (glyphs.find((g) => g.start <= at && at < g.end) ?? glyphs.find((g) => g.end === at))?.size ?? null;
  };
  const current = useRef({ styles, size: null as number | null, view });
  current.current = { styles, size: pageSize(), view };

  /** Whether the selection runs from one table cell to another. */
  const acrossCells = () => {
    if (anchor === null || anchor === cursor) return false;
    const a = cellOf(pages, anchor);
    const b = cellOf(pages, cursor);
    return !!a && !!b && a.table === b.table && a.from !== b.from;
  };
  const across = useRef(false);
  across.current = acrossCells();

  /** Set once the table commands exist. */
  const formatCells = useRef<(op: FormatOp) => void>(() => {});
  const alignCells = useRef<(align: string) => void>(() => {});

  const format = useCallback(
    (op: FormatOp) => {
      const range = formatted.current();
      if (current.current.view !== "design") return setNotice("Formatting works in Design view.");
      if (across.current) return formatCells.current(op);
      if (!range) return setNotice("Select some text first.");
      onDocument("format", { ...range, op });
    },
    [onDocument],
  );

  /** The selection, or the caret, for paragraph commands. */
  const lines = useRef({ from: 0, to: 0 });
  lines.current = { from: Math.min(anchor ?? cursor, cursor), to: Math.max(anchor ?? cursor, cursor) };
  const arrange = useCallback(
    (op: ParagraphOp) => {
      if (current.current.view !== "design") return setNotice("Paragraph settings work in Design view.");
      if (across.current) {
        if (op.op !== "set" || op.style !== "align" || op.value === "justify") {
          return setNotice("Only alignment can be set for several cells at once.");
        }
        return alignCells.current(op.value ?? "");
      }
      const found = chosen.current;
      if (found && op.op === "set" && op.style === "align" && op.value !== "justify") {
        if ("picture" in found && !found.picture.inline) {
          return void onDocument("picture", { op: { op: "change", at: found.from, picture: { ...found.picture, align: op.value } } });
        }
        if ("shape" in found && found.shape.kind !== "divider" && !found.shape.inline) {
          return void changeShape(found.from, { ...found.shape, align: op.value });
        }
      }
      // Read when the command runs, so that earlier typing is included.
      run(async () => {
        const target = open.current;
        if (!target) return;
        const at = cursors.current.get(target.id)!;
        const other = selection.current ?? at;
        return invoke<Snapshot>("paragraph", { id: target.id, from: Math.min(at, other), to: Math.max(at, other), op });
      });
    },
    [run],
  );

  const restyle = useCallback(
    (op: StyleOp) =>
      run(async () => {
        const target = open.current;
        if (!target) return;
        const at = cursors.current.get(target.id)!;
        const other = selection.current ?? at;
        return invoke<Snapshot>("style", { id: target.id, from: Math.min(at, other), to: Math.max(at, other), op });
      }),
    [run],
  );

  /** Replaces in turn with other commands, and reports what was done. */
  const replaceText = useCallback(
    (query: Query, withText: string, only: number | null) =>
      new Promise<{ count: number; skipped: number }>((resolve) => {
        run(async () => {
          const target = open.current;
          if (!target) return;
          const done = await invoke<{ snapshot: Snapshot; count: number; skipped: number }>("replace_text", {
            id: target.id,
            query,
            with: withText,
            only,
            by: reviewer(),
          });
          resolve(done);
          return done.snapshot;
        });
      }),
    [run],
  );

  /** Rejects with what went wrong, for the dialog to show. */
  const createFromTemplate = (template: string) =>
    new Promise<void>((resolve, reject) =>
      run(async () => {
        try {
          const next = await invoke<Snapshot>("new_from_template", { template });
          resolve();
          return next;
        } catch (error) {
          reject(error);
        }
      }),
    );

  const downloadPackages = () => {
    const target = open.current?.id;
    if (!target) return;
    setDownloading(true);
    invoke<string[]>("download_packages", { id: target })
      .then((fetched) => setNotice(`Downloaded ${fetched.join(", ")}.`))
      .catch((error) => setNotice(String(error)))
      .finally(() => {
        setDownloading(false);
        void render(performance.now());
      });
  };

  caretPage.current = pages.length ? caretAt(pages, source, cursor).page : 0;
  /** The picture that is selected, if the selection is exactly one. */
  const picture =
    anchor === null
      ? undefined
      : pages
          .flatMap((p): Placed[] => [...p.pictures, ...p.shapes, ...p.marks, ...p.codes])
          .find((p) => p.from === Math.min(anchor, cursor) && p.to === Math.max(anchor, cursor));
  const chosen = useRef(picture);
  chosen.current = picture;

  const changeShape = useCallback(
    (at: number, next: Component) => onDocument("component", { op: { op: "change", at, component: next } }),
    [onDocument],
  );

  const changePicture = useCallback(
    (op: PictureOp) => onDocument("picture", { op }),
    [onDocument],
  );

  const insertCode = useCallback(
    (kind: Code["kind"]) => {
      if (current.current.view !== "design") return setNotice("Codes can be inserted in Design view.");
      const code: Code =
        kind === "qr"
          ? { kind, value: '"TypeSmith"', width: 3, height: 3 }
          : { kind, value: '"TYPESMITH"', width: 6, height: 2 };
      const at = cursors.current.get(open.current?.id ?? -1);
      if (at !== undefined) onDocument("code", { op: { op: "insert", from: at, to: at, code, file: "" } });
    },
    [onDocument],
  );

  /** Runs an insert of a chart, subreport or shared block at the caret. */
  const insertAtCaret = useCallback(
    (command: "part" | "block_insert", args: Record<string, unknown>) => {
      if (current.current.view !== "design") return setNotice("This can be inserted in Design view.");
      const at = cursors.current.get(open.current?.id ?? -1);
      if (at !== undefined) onDocument(command, { at, ...args });
    },
    [onDocument],
  );

  const insertPicture = useCallback(
    (inline: boolean) => {
      if (current.current.view !== "design") return setNotice("Pictures can be inserted in Design view.");
      run(async () => {
        const target = open.current;
        if (!target) return;
        const at = cursors.current.get(target.id)!;
        return invoke<Snapshot>("insert_picture", { id: target.id, at, inline });
      });
    },
    [run],
  );

  /** The container, columns, divider or spacer at the caret. */
  const [component, setComponent] = useState<ComponentState | null>(null);

  const insertComponent = useCallback(
    (name: string) => {
      if (current.current.view !== "design") return setNotice("Components can be inserted in Design view.");
      const at = open.current ? cursors.current.get(open.current.id) : undefined;
      if (at !== undefined) onDocument("component", { op: { op: "insert", at, name } });
    },
    [onDocument],
  );

  /** The table the caret is in. */
  const [table, setTable] = useState<TableState | null>(null);
  const [newTable, setNewTable] = useState(false);
  const [templates, setTemplates] = useState(false);
  const [part, setPart] = useState<"chart" | "subreport" | null>(null);
  const [sharing, setSharing] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [help, setHelp] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const [connecting, setConnecting] = useState(false);
  /** Counts the times the saved connections may have changed. */
  const [connectionsChanged, setConnectionsChanged] = useState(0);
  const [packing, setPacking] = useState(false);
  const publishSecret = useRef({ key: "", password: "" });
  /** Says that output carries tracked changes as if accepted. */
  const noteAccepted = () => {
    const waiting = review.current.tracked.changes.length;
    if (waiting) {
      setNotice(`${waiting} tracked ${waiting === 1 ? "change is" : "changes are"} waiting. The output shows the text with them accepted.`);
    }
  };
  const exportAs = (choice: ExportChoice) =>
    run(async () => {
      if (!open.current) return;
      noteAccepted();
      return invoke("export_document", { id: open.current.id, options: choice, zip: choice.zip });
    });
  const tableState = useRef(table);
  tableState.current = table;

  const insertTable = useCallback(
    (options: NewTable) => {
      const at = open.current ? cursors.current.get(open.current.id) : undefined;
      if (at !== undefined) onDocument("table", { op: { op: "insert", at, ...options } });
    },
    [onDocument],
  );

  /** Changes the table at the caret, or between the ends of the selection. */
  const changeTable = useCallback(
    (change: TableAction) =>
      run(async () => {
        const target = open.current;
        if (!target) return;
        const at = cursors.current.get(target.id)!;
        const to = selection.current ?? at;
        return invoke<Snapshot>("table", { id: target.id, op: { ...change, at, to } });
      }),
    [run],
  );

  /** Tab and Enter in a cell. In a list they keep their usual work. */
  const cellKey = useCallback(
    (key: "next" | "previous" | "down") =>
      run(async () => {
        const target = open.current;
        if (!target) return;
        const at = cursors.current.get(target.id)!;
        const state = await invoke<TableState | null>("table_state", { id: target.id, at });
        if (!state) return;
        if (!state.inList) return invoke<Snapshot>("table", { id: target.id, op: { op: "move", at, to: key } });
        if (key === "down") return invoke<Snapshot>("apply", { id: target.id, edit: { kind: "paragraph", at }, by: reviewer() });
        const op = { op: "level", by: key === "next" ? 1 : -1 };
        return invoke<Snapshot>("paragraph", { id: target.id, from: at, to: at, op });
      }),
    [run],
  );

  pasteCells.current = (html, text) => {
    const clip = cellsToPaste(html, text, across.current);
    if (clip) changeTable({ op: "paste", clip });
    return !!clip;
  };
  formatCells.current = (format) => changeTable({ op: "format", format });
  alignCells.current = (align) => changeTable({ op: "style", align });

  /** Selects a row, column or other part of the table at the caret. */
  const selectCells = useCallback(
    (scope: Scope) => {
      const state = tableState.current;
      const at = open.current ? cursors.current.get(open.current.id) : undefined;
      if (!state || at === undefined) return;
      const cell = cellOf(shown.current, at);
      const found = cell && scopeCells(shown.current, cell, scope, state);
      if (!found) return setNotice(`This table has no ${scope}.`);
      const [first, last] = found;
      if (first.from === last.from) select(null, first.from);
      else select(first.from, last.from);
    },
    [select],
  );

  /** A table command from the menu. */
  const tableCommand = useCallback(
    (name: string) => {
      const state = tableState.current;
      if (!state) return setNotice("Put the caret in a table first.");
      const header = state.row < state.headerRows;
      const footer = state.row >= state.rows - state.footerRows;
      const actions: Record<string, TableAction> = {
        rowAbove: { op: "insertRow", below: false },
        rowBelow: { op: "insertRow", below: true },
        columnLeft: { op: "insertColumn", right: false },
        columnRight: { op: "insertColumn", right: true },
        deleteRow: { op: "deleteRow" },
        deleteColumn: { op: "deleteColumn" },
        delete: { op: "delete" },
        merge: { op: "merge" },
        split: { op: "split" },
        header: { op: "header", on: !header },
        footer: { op: "footer", on: !footer },
        repeat: { op: "repeat", on: !state.repeatHeader },
        evenColumns: { op: "distribute", columns: true },
        evenRows: { op: "distribute", columns: false },
        autoFit: { op: "autoFit" },
      };
      if (actions[name]) changeTable(actions[name]);
    },
    [changeTable],
  );

  /** The link, badge or indicator at the caret. */
  const [inline, setInline] = useState<InlineState | null>(null);
  const [picker, setPicker] = useState<"link" | "symbol" | "emoji" | null>(null);

  const insertInline = useCallback(
    (name: Inline["kind"], url: string | null = null, text: string | null = null) => {
      if (current.current.view !== "design") return setNotice("This can be inserted in Design view.");
      const at = open.current ? cursors.current.get(open.current.id) : undefined;
      if (at === undefined) return;
      const other = selection.current ?? at;
      // Only a link or badge takes the selected text; the rest go after it.
      const to = Math.max(at, other);
      const from = name === "link" || name === "badge" ? Math.min(at, other) : to;
      onDocument("inline", { op: { op: "insert", from, to, name, url, text } });
    },
    [onDocument],
  );

  const pickerFor = useCallback((name: "link" | "symbol" | "emoji") => {
    if (current.current.view !== "design") return setNotice("This can be inserted in Design view.");
    setPicker(name);
  }, []);

  /** The latest layout, for callbacks that outlive a render. */
  const layouts = useRef(laid);
  layouts.current = laid;

  /** Moves into the header or footer of a page, adding one if there is none. */
  const enter = useCallback(
    (kind: Kind, index: number) =>
      run(async () => {
        const target = open.current;
        if (!target) return;
        let next: Snapshot | undefined;
        if (!shownOn(target.headers.regions, kind, layouts.current, index)) {
          const op: HeaderOp = { op: "set", first: false, even: false };
          const cursor = cursors.current.get(target.id)!;
          next = await invoke<Snapshot>("header", { id: target.id, op, section: 0, cursor });
        }
        const found = shownOn((next?.document ?? target).headers.regions, kind, layouts.current, index);
        if (!found) return next;
        setSheet(index);
        if (!next?.document) return void place(found.to);
        next.document.cursor = found.to;
        return next;
      }),
    [run, place],
  );

  /** Puts the caret back in the body, near a point if one was clicked. */
  const leave = (at?: { index: number; x: number; y: number }) => {
    const body = editable(laid, headers, undefined, 0);
    const near = at ? hit(body, at.index, at.x, at.y) : null;
    place(near ?? everything(body)?.to ?? source.length);
  };

  /** A double click opens a header or footer, or leaves it. */
  const doubleClick = (index: number, x: number, y: number) => {
    const kind = marginAt(laid[index], headers, y);
    if (region && kind === kindOf(region) && index === editing) return false;
    if (kind) enter(kind, index);
    else if (region) leave({ index, x, y });
    return !!kind || !!region;
  };

  /** Inserts a page number where the caret is, going to the footer if need be. */
  const number = useCallback(
    (count: boolean, format: string) => {
      if (!regionAt(open.current?.headers.regions ?? [], cursors.current.get(open.current?.id ?? 0) ?? 0)) enter("footer", caretPage.current);
      edit((at) => ({ kind: "pageField", at, count, format }));
    },
    [enter, edit],
  );

  /** Changes the headers of the section on the page, staying on that page. */
  const reshape = useCallback(
    (op: HeaderOp) =>
      run(async () => {
        const target = open.current;
        if (!target) return;
        const old = regionAt(target.headers.regions, cursors.current.get(target.id)!);
        const section = layouts.current[page.current]?.section ?? 0;
        const next = await invoke<Snapshot>("header", { id: target.id, op, section, cursor: 0 });
        const regions = next.document!.headers.regions;
        const kept = old && shownOn(regions, kindOf(old), layouts.current, page.current);
        if (kept) next.document!.cursor = kept.to;
        return next;
      }),
    [run],
  );

  const command = useCallback(
    (name: string) => {
      // Undo in a form field belongs to that field.
      const field = window.document.activeElement?.tagName === "INPUT";
      if (field && (name === "undo" || name === "redo")) {
        window.document.execCommand(name);
        return;
      }
      const actions: Record<string, () => void> = {
        // The system commands act on whichever editor has the keyboard.
        table: () => {
          if (current.current.view !== "design") setNotice("Tables can be inserted in Design view.");
          else setNewTable(true);
        },
        qrCode: () => insertCode("qr"),
        barcode: () => insertCode("code128"),
        fromTemplate: () => setTemplates(true),
        chart: () => setPart("chart"),
        subreport: () => setPart("subreport"),
        sharedBlock: () => setSharing(true),
        picture: () => insertPicture(false),
        pictureInline: () => insertPicture(true),
        container: () => insertComponent("container"),
        card: () => insertComponent("card"),
        columnsBlock: () => insertComponent("columns"),
        divider: () => insertComponent("divider"),
        spacer: () => insertComponent("spacer"),
        rectangle: () => insertComponent("rectangle"),
        square: () => insertComponent("square"),
        circle: () => insertComponent("circle"),
        ellipse: () => insertComponent("ellipse"),
        lineShape: () => insertComponent("line"),
        badge: () => insertInline("badge"),
        checkbox: () => insertInline("checkbox"),
        radio: () => insertInline("radio"),
        progress: () => insertInline("progress"),
        status: () => insertInline("status"),
        rating: () => insertInline("rating"),
        link: () => pickerFor("link"),
        symbol: () => pickerFor("symbol"),
        emoji: () => pickerFor("emoji"),
        pageSetup: () => void showPageSetup(),
        columns: () => void showPageSetup(),
        breaks: () => {
          if (current.current.view !== "design") setNotice("Page breaks can be inserted in Design view.");
          else edit((at) => ({ kind: "pageBreak", at }));
        },
        sectionBreak: () => {
          if (current.current.view !== "design") setNotice("Section breaks can be inserted in Design view.");
          else edit((at) => ({ kind: "sectionBreak", at }));
        },
        fitWidth: () => {
          const area = window.document.querySelector(".design");
          const page = shown.current[0];
          // The padding on both sides of the page.
          if (area && page) setZoom(clamp(Math.floor(((area.clientWidth - 48) / (page.width * SCALE)) * 100), 25, 400));
        },
        fitPage: () => {
          const area = window.document.querySelector(".design");
          const page = shown.current[0];
          if (area && page) setZoom(fitPage({ width: area.clientWidth, height: area.clientHeight }, page, SCALE));
        },
        pagesAcross: () => setSideBySide((on) => !on),
        reading: () => setPresenting("reading"),
        readAloud: () => readAloud.current(),
        searchTools: () => searchBox.current?.focus(),
        rulers: () => setRulers((on) => !on),
        grid: () => setGrid((on) => !on),
        snap: () => setSnapping((on) => !on),
        clearGuides: () => clearing.current(),
        printPreview: () => setPresenting("preview"),
        header: () => enter("header", caretPage.current),
        footer: () => enter("footer", caretPage.current),
        pageNumber: () => number(false, "1"),
        alignLeft: () => arrange({ op: "set", style: "align", value: "left" }),
        alignCenter: () => arrange({ op: "set", style: "align", value: "center" }),
        alignRight: () => arrange({ op: "set", style: "align", value: "right" }),
        justify: () => arrange({ op: "set", style: "align", value: "justify" }),
        bullets: () => arrange({ op: "list", kind: "bullet" }),
        numbers: () => arrange({ op: "list", kind: "number" }),
        symbols: () => setSymbols((on) => !on),
        find: () => {
          if (current.current.view === "design") setFinding(true);
          else window.dispatchEvent(new Event("typesmith:find"));
        },
        growSize: () => resize(1),
        shrinkSize: () => resize(-1),
        clearFormat: () => format({ op: "clear" }),
        cut: () => window.document.execCommand("cut"),
        copy: () => window.document.execCommand("copy"),
        paste: () => void pasteFromClipboard(false),
        pasteText: () => void pasteFromClipboard(true),
        selectAll: () => {
          const all = window.document.activeElement?.classList.contains("caret") && everything(shown.current);
          if (all) select(all.from, all.to);
          else window.document.execCommand("selectAll");
        },
        new: () => call("new_tab"),
        open: () => call("open", { path: null }),
        save: () => onDocument("save", { choose: false }),
        saveAs: () => onDocument("save", { choose: true }),
        saveAll: () => call("save_all"),
        comment: () => {
          panel("comments", true);
          setNewComment((n) => n + 1);
        },
        cleanCopy: () =>
          run(async () => (open.current ? void (await invoke("save_clean_copy", { id: open.current.id })) : undefined)),
        previousComment: () => stepping.current(false),
        nextComment: () => stepping.current(true),
        markup: () => setShowMarkup((shown) => !shown),
        viewing: () => setViewing((on) => !on),
        track: () => {
          const on = !review.current.tracked.on;
          // Changes are signed, so the panel asks for a name first.
          if (on) panel("changes", true);
          run(async () => {
            const target = open.current;
            if (!target) return;
            const cursor = cursors.current.get(target.id)!;
            return invoke<Snapshot>("track", { id: target.id, op: { op: "switch", on }, cursor });
          });
        },
        exportPdf: () => {
          if (open.current) setExporting(true);
        },
        connections: () => setConnecting(true),
        exportReport: () => {
          if (open.current) setPacking(true);
        },
        publish: () => {
          if (open.current) setPublishing(true);
        },
        print: () =>
          run(async () => {
            if (!open.current) return;
            noteAccepted();
            return invoke("print_document", { id: open.current.id });
          }),
        help: () => setHelp(true),
        close: () => onDocument("close", { which: "one" }),
        closeOthers: () => onDocument("close", { which: "others" }),
        closeAll: () => onDocument("close", { which: "all" }),
        undo: () => onDocument("history", { redo: false }),
        redo: () => onDocument("history", { redo: true }),
        design: () => {
          setView("design");
          if (open.current) snap.current.add(open.current.id);
          void render(performance.now());
        },
        source: () => setView("source"),
        properties: () => panel("properties", true),
        contents: () => addContents("headings"),
        footnote: () => addNote("foot"),
        endnote: () => addNote("end"),
        ribbon: () => setRibbonClosed((closed) => !closed),
        theme: () =>
          setTheme((t) => {
            const dark = t ? t === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
            return dark ? "light" : "dark";
          }),
        resetLayout: () => setLayout(defaultLayout),
      };
      async function showPageSetup() {
        if (!open.current) return;
        // After any typing that is still on its way.
        await queue.current;
        const at = cursors.current.get(open.current.id) ?? 0;
        const found = await invoke<{ section: number; setup: PageSetup } | null>("page_setup", { id: open.current.id, at });
        if (found) setSetup(found);
        else setNotice("This page is set up by code. Edit it in Source view.");
      }
      function resize(step: 1 | -1) {
        const size = Number(current.current.styles.size) || current.current.size;
        if (size !== null) format({ op: "set", style: "size", value: String(stepSize(size, step)) });
      }
      if (name.startsWith("format:")) format({ op: "toggle", style: name.slice(7) });
      else if (name.startsWith("style:")) {
        if (current.current.view !== "design") setNotice("Styles work in Design view.");
        else restyle({ op: "apply", id: name.slice(6) });
      } else if (name.startsWith("table:")) tableCommand(name.slice(6));
      else if (name.startsWith("panel:")) panel(name.slice(6) as PanelId);
      else actions[name]?.();
    },
    [call, onDocument, edit, enter, number, insertPicture, insertComponent, insertInline, pickerFor, run, render, panel, select, pasteFromClipboard, format, arrange, restyle, tableCommand],
  );

  useEffect(() => {
    call("state");
    const menu = listen<string>("command", (event) => command(event.payload));
    const changed = listen("changed", () => call("state"));
    return () => {
      void menu.then((stop) => stop());
      void changed.then((stop) => stop());
    };
  }, [call, command]);

  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.key !== "Tab" || snapshot.tabs.length < 2) return;
      event.preventDefault();
      const index = snapshot.tabs.findIndex((t) => t.id === id);
      const next = (index + (event.shiftKey ? -1 : 1) + snapshot.tabs.length) % snapshot.tabs.length;
      call("activate", { id: snapshot.tabs[next].id });
    };
    window.addEventListener("keydown", keys, true);
    return () => window.removeEventListener("keydown", keys, true);
  }, [snapshot.tabs, id, call]);

  useEffect(() => void invoke<FontFamily[]>("fonts").then(setFonts), []);

  // Shows the formatting of whatever the ribbon would change.
  useEffect(() => {
    const range = document && view === "design" ? formatted.current() : null;
    if (!range) return setStyles({});
    let latest = true;
    void invoke<Styles>("format_state", { id, ...range }).then((found) => latest && setStyles(found));
    return () => {
      latest = false;
    };
  }, [id, document?.text, anchor, cursor, rendered, view]);

  useEffect(() => {
    if (!document || view !== "design") return setParagraph({});
    let latest = true;
    void invoke<Styles>("paragraph_state", { id, ...lines.current }).then((found) => latest && setParagraph(found));
    return () => {
      latest = false;
    };
  }, [id, document?.text, anchor, cursor, view]);

  useEffect(() => {
    if (!document || view !== "design") return setComponent(null);
    let latest = true;
    void invoke<ComponentState | null>("component_state", { id, at: cursor }).then((found) => latest && setComponent(found));
    return () => {
      latest = false;
    };
  }, [id, document?.text, cursor, view]);

  useEffect(() => {
    if (!document || view !== "design") return setTable(null);
    let latest = true;
    void invoke<TableState | null>("table_state", { id, at: cursor }).then((found) => latest && setTable(found));
    return () => {
      latest = false;
    };
  }, [id, document?.text, cursor, view]);

  useEffect(() => {
    if (!document || view !== "design") return setInline(null);
    let latest = true;
    void invoke<InlineState | null>("inline_state", { id, at: cursor }).then((found) => latest && setInline(found));
    return () => {
      latest = false;
    };
  }, [id, document?.text, cursor, view]);

  useEffect(() => {
    if (!document) return setStyleList([]);
    let latest = true;
    void invoke<StyleInfo[]>("styles", { id }).then((found) => latest && setStyleList(found));
    return () => {
      latest = false;
    };
  }, [id, document?.text]);

  useEffect(() => localStorage.setItem("layout", JSON.stringify(layout)), [layout]);
  useEffect(() => localStorage.setItem("zoom", String(zoom)), [zoom]);
  useEffect(() => localStorage.setItem("rulers", rulers ? "shown" : ""), [rulers]);
  useEffect(() => localStorage.setItem("grid", grid ? "shown" : ""), [grid]);
  useEffect(() => localStorage.setItem("gridStep", String(gridStep)), [gridStep]);
  useEffect(() => localStorage.setItem("snap", snapping ? "" : "off"), [snapping]);
  useEffect(() => localStorage.setItem("guides", JSON.stringify(allGuides)), [allGuides]);
  useEffect(() => localStorage.setItem("pages", sideBySide ? "across" : ""), [sideBySide]);
  useEffect(() => localStorage.setItem("ribbon", ribbonClosed ? "closed" : ""), [ribbonClosed]);
  useEffect(() => {
    localStorage.setItem("theme", theme);
    if (theme) window.document.documentElement.dataset.theme = theme;
  }, [theme]);

  const goTo = (offset: number) => {
    place(offset);
    setRevision((r) => r + 1);
  };

  const goToProblem = (problem: Diagnostic) => {
    if (!document || problem.file !== null || problem.line === null) return;
    const lines = document.text.replaceAll("\r\n", "\n").split("\n");
    setView("source");
    goTo(fromEditor(document.text, atLine(lines, problem.line, problem.column!)));
  };

  const [settings, setSettings] = useState<Settings | null>(null);
  useEffect(() => {
    const id = document?.id;
    if (id === undefined) return setSettings(null);
    let latest = true;
    void invoke<Settings | null>("template_settings", { id }).then((found) => latest && setSettings(found));
    return () => {
      latest = false;
    };
    // A download makes the template's settings readable.
  }, [document?.id, document?.text, downloading]);

  const [codeItems, setCodeItems] = useState<CodeItem[]>([]);
  useEffect(() => {
    const id = document?.id;
    if (id === undefined) return setCodeItems([]);
    let latest = true;
    void invoke<CodeItem[]>("code_items", { id }).then((found) => latest && setCodeItems(found));
    return () => {
      latest = false;
    };
  }, [document?.id, document?.text]);

  /** Resolves to false when refused. */
  const script = (op: object) =>
    new Promise<boolean>((resolve) =>
      run(async () => {
        const target = open.current;
        if (!target) return resolve(false);
        const cursor = cursors.current.get(target.id)!;
        try {
          const next = await invoke<Snapshot>("script", { id: target.id, op, cursor });
          resolve(true);
          return next;
        } catch (error) {
          resolve(false);
          throw error;
        }
      }),
    );

  const [found, setFound] = useState<References>(NONE);
  const [noteFocus, setNoteFocus] = useState<number | null>(null);
  useEffect(() => {
    const id = document?.id;
    if (id === undefined) return setFound(NONE);
    let latest = true;
    void invoke<References>("references", { id }).then((now) => latest && setFound(now));
    return () => {
      latest = false;
    };
  }, [document?.id, document?.text]);

  /** `make` is given the caret, after any typing still on its way. */
  const reference = (make: (at: number) => object, then?: (cursor: number) => void) =>
    run(async () => {
      const target = open.current;
      if (!target) return;
      const cursor = cursors.current.get(target.id)!;
      const next = await invoke<Snapshot>("reference", { id: target.id, op: make(cursor), cursor });
      then?.(next.document!.cursor!);
      return next;
    });
  const addContents = (kind: Contents["kind"]) => {
    panel("references", true);
    reference((at) => ({ op: "insertContents", at, kind }));
  };
  const addNote = (kind: "foot" | "end") => {
    panel("references", true);
    reference((at) => ({ op: "insertNote", at, kind, text: "" }), setNoteFocus);
  };

  const [sourcesInfo, setSourcesInfo] = useState<SourcesInfo>(NO_SOURCES);
  const [sourcesRevision, setSourcesRevision] = useState(0);
  useEffect(() => {
    const id = document?.id;
    if (id === undefined) return setSourcesInfo(NO_SOURCES);
    let latest = true;
    void invoke<SourcesInfo>("sources_info", { id }).then((now) => latest && setSourcesInfo(now));
    return () => {
      latest = false;
    };
  }, [document?.id, document?.text, sourcesRevision]);

  /** A change to the file of sources, after which the page is laid out again. */
  const changeSources = (command: string, args: Record<string, unknown> = {}) =>
    new Promise<boolean>((resolve) =>
      run(async () => {
        if (!open.current) return resolve(false);
        try {
          const done = await invoke<unknown>(command, { id: open.current.id, ...args });
          // Adding the first source may have saved the document.
          const next = await invoke<Snapshot>("state");
          setSourcesRevision((r) => r + 1);
          void render(performance.now());
          resolve(done !== false);
          return next;
        } catch (error) {
          resolve(false);
          throw error;
        }
      }),
    );

  const cite = (make: (at: number) => object) =>
    run(async () => {
      const target = open.current;
      if (!target) return;
      const cursor = cursors.current.get(target.id)!;
      return invoke<Snapshot>("cite", { id: target.id, op: make(cursor), cursor });
    });

  const [comments, setComments] = useState<Comment[]>([]);
  const stepComment = (forward: boolean) => {
    const target = open.current;
    if (!target) return;
    const threads = comments.filter((c) => bySomeone(c, from));
    const found = nextComment(threads, activeComment, cursors.current.get(target.id) ?? 0, forward);
    if (!found) return setNotice("No open comments.");
    setActiveChange(null);
    setActiveComment(found.id);
    panel("comments", true);
    if (view === "design") select(null, found.from);
    else goTo(found.from);
  };
  stepping.current = stepComment;
  useEffect(() => {
    const id = document?.id;
    if (id === undefined) return setComments([]);
    let latest = true;
    void invoke<Comment[]>("comments_list", { id }).then((now) => latest && setComments(now));
    return () => {
      latest = false;
    };
  }, [document?.id, document?.text]);
  useEffect(() => localStorage.setItem("author", author), [author]);
  useEffect(() => {
    const id = document?.id;
    if (id === undefined) return setTracked(NOT_TRACKED);
    let latest = true;
    void invoke<Tracking>("tracking_info", { id }).then((now) => latest && setTracked(now));
    return () => {
      latest = false;
    };
  }, [document?.id, document?.text]);
  const track = (op: object) =>
    run(async () => {
      const target = open.current;
      if (!target) return;
      const cursor = cursors.current.get(target.id)!;
      return invoke<Snapshot>("track", { id: target.id, op, cursor });
    });
  /** `make` is given the selection or caret, after any typing still on its way. */
  const comment = (make: (from: number, to: number) => object) =>
    run(async () => {
      const target = open.current;
      if (!target) return;
      const cursor = cursors.current.get(target.id)!;
      const other = selection.current ?? cursor;
      const op = make(Math.min(cursor, other), Math.max(cursor, other));
      return invoke<Snapshot>("comment", { id: target.id, op, cursor });
    });
  const signed = () => ({ author: author.trim(), date: today() });

  useEffect(() => localStorage.setItem("dialect", dialect), [dialect]);
  useEffect(() => localStorage.setItem("markup", showMarkup ? "" : "hidden"), [showMarkup]);
  // Another document has other authors.
  useEffect(() => setFrom(""), [document?.id]);
  useEffect(() => localStorage.setItem("dictionary", JSON.stringify(dictionary)), [dictionary]);
  const checking = layout.panels.proof.visible;
  useEffect(() => {
    const id = document?.id;
    if (id === undefined || !checking) return setReport(null);
    let latest = true;
    // Waits for a pause in typing.
    const timer = setTimeout(() => {
      invoke<Report>("proof", { id, dialect, known: dictionary }).then(
        (found) => latest && setReport({ id, found }),
        (error) => latest && setNotice(String(error)),
      );
    }, 400);
    return () => {
      latest = false;
      clearTimeout(timer);
    };
  }, [document?.id, document?.text, checking, dialect, dictionary]);
  useEffect(() => {
    const id = document?.id;
    if (id === undefined) return setWordCounts(null);
    let latest = true;
    const timer = setTimeout(() => {
      const from = Math.min(anchor ?? cursor, cursor);
      const to = Math.max(anchor ?? cursor, cursor);
      void invoke<WordCounts>("word_counts", { id, from, to }).then((found) => latest && setWordCounts(found));
    }, 250);
    return () => {
      latest = false;
      clearTimeout(timer);
    };
  }, [document?.id, document?.text, anchor, cursor]);
  // Findings of another document, or ones ignored, mark nothing.
  const proofed = report && report.id === document?.id ? report.found : null;
  const applyFix = (fix: Fix) =>
    run(async () => {
      const target = open.current;
      if (!target) return;
      return invoke<Snapshot>("apply", {
        id: target.id,
        edit: { kind: "replace", from: fix.from, to: fix.to, text: fix.text },
        by: reviewer(),
      });
    });

  const [dataInfo, setDataInfo] = useState<DataInfo | null>(null);
  const [dataRevision, setDataRevision] = useState(0);
  useEffect(() => {
    const id = document?.id;
    if (id === undefined) return setDataInfo(null);
    let latest = true;
    void invoke<DataInfo>("data_info", { id }).then((found) => latest && setDataInfo(found));
    return () => {
      latest = false;
    };
  }, [document?.id, document?.text, snapshot, dataRevision]);
  const selectedField =
    dataInfo?.fields.find((f) =>
      anchor !== null && anchor !== cursor
        ? f.from === Math.min(anchor, cursor) && f.to === Math.max(anchor, cursor)
        : f.from < cursor && cursor <= f.to,
    ) ?? null;
  /** Lays the page out again after the data changed. */
  const refreshData = () => {
    setDataRevision((r) => r + 1);
    void render(performance.now());
  };
  const changeData = (command?: "save_data" | "load_data" | "load_schema", args: Record<string, unknown> = {}) =>
    run(async () => {
      if (!open.current) return;
      if (command) await invoke(command, { id: open.current.id, ...args });
      // Loading may have saved the document first.
      const next = await invoke<Snapshot>("state");
      refreshData();
      return next;
    });

  const content = {
    data: (
      <DataPanel
        info={dataInfo}
        selected={selectedField}
        disabled={!document || view !== "design" || failed > 0}
        insert={(bound) => {
          // Within a repeating row, an item of its list means this row's item.
          const path = table?.repeat?.part === "row" ? inRow(bound, table.repeat.list) : bound;
          const other = anchor ?? cursor;
          onDocument("data_field", {
            op: { op: "insert", from: Math.min(cursor, other), to: Math.max(cursor, other), path, file: "" },
          });
        }}
        change={(at, path) => onDocument("data_field", { op: { op: "change", at, path } })}
        remove={(at) => onDocument("data_field", { op: { op: "remove", at } })}
        save={(text) => changeData("save_data", { text })}
        load={() => changeData("load_data")}
        reload={refreshData}
        loadSchema={() => changeData("load_schema")}
        source={
          document && (
            <ConnectionData
              key={document.id}
              document={document.id}
              version={`${snapshot.tabs.find((t) => t.id === document.id)?.name ?? ""} ${connectionsChanged}`}
              filled={() => changeData()}
              manage={() => setConnecting(true)}
            />
          )
        }
        setup={(next) => onDocument("data_field", { op: { op: "setup", at: cursor, setup: next } })}
      />
    ),
    code: (
      <CodePanel
        key={document?.id}
        items={codeItems}
        change={(at, code) => script({ op: "change", at, code })}
        setField={(at, name, value) => void script({ op: "field", at, name, value })}
        insert={(code) => script({ op: "insert", code })}
        go={(at) => {
          setView("source");
          goTo(at);
        }}
        disabled={!document}
      />
    ),
    references: (
      <ReferencesPanel
        key={document?.id}
        found={found}
        focus={noteFocus}
        change={(op) => {
          setNoteFocus(null);
          reference(() => op);
        }}
        addContents={addContents}
        atCaret={(op) => reference((at) => ({ ...op, at }))}
        go={(at) => {
          setView("source");
          goTo(at);
        }}
        disabled={!document}
      />
    ),
    sources: (
      <SourcesPanel
        key={document?.id}
        info={sourcesInfo}
        cite={(key, supplement, prose) => cite((at) => ({ op: "cite", at, key, supplement, prose, file: "" }))}
        change={(op) => cite(() => op)}
        save={(key, fields) => changeSources("write_source", { key, fields })}
        remove={(key) => void changeSources("delete_source", { key })}
        importFile={() => void changeSources("import_sources")}
        go={(at) => {
          setView("source");
          goTo(at);
        }}
        disabled={!document}
      />
    ),
    comments: (
      <CommentsPanel
        key={document?.id}
        found={comments}
        names={authors(comments, tracked.changes)}
        from={from}
        setFrom={setFrom}
        author={author}
        setAuthor={setAuthor}
        add={(text) => comment((from, to) => ({ op: "add", from, to, text, ...signed() }))}
        change={(op) => comment(() => op)}
        reply={(id, text) => comment(() => ({ op: "reply", id, text, ...signed() }))}
        go={(item) => {
          setActiveComment(item.id);
          setActiveChange(null);
          if (view === "design") select(null, item.from);
          else goTo(item.from);
        }}
        active={activeComment}
        focusNew={newComment}
        cleanCopy={() => command("cleanCopy")}
        disabled={!document}
      />
    ),
    changes: (
      <ChangesPanel
        tracked={tracked}
        names={authors(comments, tracked.changes)}
        from={from}
        setFrom={setFrom}
        author={author}
        setAuthor={setAuthor}
        change={track}
        toggle={() => command("track")}
        go={(item) => {
          setActiveChange(item.id);
          if (view === "design") select(null, item.from);
          else goTo(item.from);
        }}
        active={activeChange}
        cleanCopy={() => command("cleanCopy")}
        disabled={!document}
      />
    ),
    proof: (
      <ProofPanel
        report={proofed}
        dialect={dialect}
        setDialect={setDialect}
        dictionary={dictionary}
        setDictionary={setDictionary}
        ignored={ignored}
        ignore={(key) => setIgnored((before) => new Set(before).add(key))}
        go={(item) => {
          if (view === "design") select(item.from, item.to);
          else goTo(item.from);
        }}
        apply={applyFix}
      />
    ),
    structure: <Structure document={document} go={goTo} />,
    diagnostics: <Diagnostics found={diagnostics} go={goToProblem} />,
    properties: (
      <Inspector
        tableCaption={
          table && (
            <Field
              key={captionAt(found.targets, cursor)?.from}
              label="Caption"
              value={plainText(captionAt(found.targets, cursor)?.title ?? "")}
              commit={(value) => reference((at) => ({ op: "caption", at, text: value ? escapeMarkup(value) : null }))}
            />
          )
        }
        picture={picture && ("picture" in picture || "code" in picture) ? picture : undefined}
        change={(next) => picture && changePicture({ op: "change", at: picture.from, picture: next })}
        paragraph={paragraph}
        arrange={arrange}
        character={styles}
        format={format}
        styles={styleList}
        restyle={restyle}
        fonts={fonts}
        component={component}
        table={table}
        changeTable={changeTable}
        selectCells={selectCells}
        lists={lists(parseData(dataInfo?.text ?? null).data)}
        conditionFields={conditionFields(
          parseData(dataInfo?.text ?? null).data,
          dataInfo?.setup?.parameters.map((p) => p.name) ?? [],
          table?.repeat?.part ? table.repeat.list : null,
        )}
        conditions={dataInfo?.conditions ?? []}
        addCondition={(when) => {
          const other = anchor ?? cursor;
          onDocument("block_condition", {
            op: { op: "add", from: Math.min(cursor, other), to: Math.max(cursor, other), when, file: "" },
          });
        }}
        changeCondition={(at, when) => onDocument("block_condition", { op: { op: "change", at, when } })}
        removeCondition={(at) => onDocument("block_condition", { op: { op: "remove", at } })}
        watermark={dataInfo?.watermark ?? null}
        setWatermark={(mark) => onDocument("set_watermark", { mark })}
        changeCode={(at, code) => onDocument("code", { op: { op: "change", at, code } })}
        removeCode={(at) => onDocument("code", { op: { op: "remove", at } })}
        inline={inline}
        restyleInline={(item) => inline && onDocument("inline", { op: { op: "change", at: inline.from, item } })}
        removeInline={(keep) => inline && onDocument("inline", { op: { op: "remove", at: inline.from, keep } })}
        reshape={(next) => component && onDocument("component", { op: { op: "change", at: component.from, component: next } })}
        remove={(keep) => component && onDocument("component", { op: { op: "remove", at: component.from, keep } })}
        disabled={!document || view !== "design" || failed > 0}
        settings={
          settings && (
            <TemplateSettings
              key={document?.id}
              found={settings}
              change={(path, value) => onDocument("set_setting", { path, value, cursor })}
            />
          )
        }
        document={<PropertyForm document={document} apply={(properties) => onDocument("set_properties", { properties, cursor })} />}
      />
    ),
  };
  const panels = { layout, setLayout, content };

  /** Gives the keyboard back to the text before a command from the search acts. */
  const runFound = (entry: Entry) => {
    window.document.querySelector<HTMLElement>(".design textarea.caret, .source .cm-content")?.focus({ preventScroll: true });
    if ("command" in entry.run) return command(entry.run.command);
    setTab(entry.run.tab);
    setRibbonClosed(false);
    setAsked(entry.run);
  };
  useEffect(() => {
    if (!asked) return;
    setAsked(null);
    const control = findControl(asked.group, asked.control);
    if (!control || control.matches(":disabled")) return setNotice(`${asked.control} cannot be used here.`);
    // Buttons and tick boxes act at once; a field is left for the value.
    if (control instanceof HTMLButtonElement || (control instanceof HTMLInputElement && control.type === "checkbox")) control.click();
    else control.focus();
  }, [asked]);

  /** Each start or stop outdates what an earlier one was waiting for. */
  const reading = useRef(0);
  const silence = () => {
    reading.current += 1;
    hush();
    setSpeaking(false);
  };
  readAloud.current = () => {
    if (speaking) return silence();
    const target = open.current;
    if (!target) return;
    if (!window.speechSynthesis) return setNotice("This system has no voice to read with.");
    const turn = ++reading.current;
    setSpeaking(true);
    const { from, to } = lines.current;
    void invoke<string>("spoken", { id: target.id, from, to }).then(
      (text) => {
        if (reading.current !== turn) return;
        speak(text, dialect, () => reading.current === turn && setSpeaking(false));
      },
      (error) => {
        silence();
        setNotice(String(error));
      },
    );
  };
  // Leaving a document, or the window, stops the voice.
  useEffect(() => () => silence(), [document?.id]);

  const scale = (SCALE * zoom) / 100;
  const guideFile = snapshot.tabs.find((t) => t.id === document?.id)?.path ?? `tab ${document?.id}`;
  const placed = allGuides[guideFile] ?? NO_GUIDES;
  /** A guide being dragged; `at` is null while the pointer is off the pages. */
  const [moving, setMoving] = useState<{ axis: Axis; index: number; at: number | null } | null>(null);
  const guides = useMemo<Guides>(() => {
    if (!moving) return placed;
    const line = [...placed[moving.axis]];
    if (moving.at === null) line.splice(moving.index, 1);
    else line[moving.index] = moving.at;
    return { ...placed, [moving.axis]: line };
  }, [placed, moving]);
  const gridPoints = grid ? gridStep * RULER_CM : null;
  const snapper = (axis: Axis, value: number) => (snapping ? settle(value, placed[axis], gridPoints, 6 / scale) : value);
  const keepGuides = (next: Guides) => setAllGuides((all) => ({ ...all, [guideFile]: next }));
  clearing.current = () => keepGuides(NO_GUIDES);
  /** Follows a guide being placed or moved. Letting go off the pages drops it. */
  const dragGuide = (axis: Axis, index: number, event: ReactMouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    const where = (e: MouseEvent) => {
      for (const sheet of window.document.querySelectorAll(".design .page")) {
        const box = sheet.getBoundingClientRect();
        if (e.clientX < box.left || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom) continue;
        const at = (axis === "x" ? e.clientX - box.left : e.clientY - box.top) / scale;
        return snapping && gridPoints ? settle(at, [], gridPoints, 6 / scale) : at;
      }
      return null;
    };
    const follow = (e: MouseEvent) => setMoving({ axis, index, at: where(e) });
    const finish = (e: MouseEvent) => {
      window.removeEventListener("mousemove", follow);
      window.removeEventListener("mouseup", finish);
      setMoving(null);
      const at = where(e);
      const line = [...placed[axis]];
      // A click that did not move leaves a placed guide where it is.
      if (at === null) line.splice(index, 1);
      else if (e.clientX !== event.clientX || e.clientY !== event.clientY) line[index] = at;
      keepGuides({ ...placed, [axis]: line });
    };
    window.addEventListener("mousemove", follow);
    window.addEventListener("mouseup", finish);
  };
  const grabGuide = (axis: Axis, index: number, event: ReactMouseEvent) => dragGuide(axis, index, event);

  const rulerPage = view === "design" && pages.length ? caretAt(pages, source, cursor).page : 0;
  const rulerSize = pages[rulerPage] ?? null;
  const measure = (name: string) => (Number(paragraph[name]) || 0) * RULER_CM;
  const setMarker = (marker: Marker, value: number) => {
    const style = marker === "left" || marker === "right" || marker === "first" ? marker : null;
    if (style) return arrange({ op: "set", style, value: value ? String(value) : null });
    const side = { marginLeft: "left", marginRight: "right", marginTop: "top", marginBottom: "bottom" }[marker as "marginLeft"];
    run(async () => {
      const target = open.current;
      if (!target) return;
      const at = cursors.current.get(target.id) ?? 0;
      const found = await invoke<{ section: number; setup: PageSetup } | null>("page_setup", { id: target.id, at });
      if (!found) return void setNotice("This page is set up by code. Edit it in Source view.");
      const setup = { ...found.setup, [side]: value };
      return invoke<Snapshot>("set_page_setup", { id: target.id, setup, section: found.section, cursor: at });
    });
  };
  const active = [view, ...(rulers ? ["rulers"] : []), ...(grid ? ["grid"] : []), ...(snapping ? ["snap"] : []), ...(sideBySide ? ["pagesAcross"] : []), ...(tracked.on ? ["track"] : []), ...(showMarkup ? ["markup"] : []), ...(viewing ? ["viewing"] : []), ...(speaking ? ["readAloud"] : []), ...Object.entries(layout.panels).flatMap(([name, p]) => (p.visible ? [`panel:${name}`] : []))];

  return (
    <div className="shell">
      <TopBar
        search={<CommandSearch hasDocument={!!document} input={searchBox} run={runFound} />}
        view={view}
        hasDocument={!!document}
        run={command}
      />
      <Ribbon
        tab={tab}
        setTab={setTab}
        collapsed={ribbonClosed}
        hasDocument={!!document}
        active={active}
        run={command}
        custom={{
          Show: (
            <label>
              Grid
              <select aria-label="Grid spacing" value={gridStep} onChange={(e) => setGridStep(Number(e.target.value))}>
                {GRID_STEPS.map((step) => (
                  <option key={step} value={step}>
                    {step} cm
                  </option>
                ))}
              </select>
            </label>
          ),
          Font: (
            <FontControls
              fonts={fonts}
              styles={styles}
              size={pageSize()}
              disabled={!document || view !== "design" || failed > 0}
              format={format}
              command={command}
            />
          ),
          Paragraph: (
            <ParagraphControls
              styles={paragraph}
              disabled={!document || view !== "design" || failed > 0}
              apply={arrange}
              symbols={symbols}
              command={command}
            />
          ),
          Styles: (
            <StyleControls
              styles={styleList}
              current={paragraph.style}
              fonts={fonts}
              disabled={!document || view !== "design" || failed > 0}
              apply={restyle}
            />
          ),
          "Indent and spacing": (
            <ParagraphLayout styles={paragraph} disabled={!document || view !== "design" || failed > 0} apply={arrange} />
          ),
        }}
      />

      {picker === "link" && document && (
        <LinkDialog
          selected={anchor !== null && anchor !== cursor}
          insert={(url, text) => insertInline("link", url, text)}
          close={() => setPicker(null)}
        />
      )}
      {(picker === "symbol" || picker === "emoji") && document && (
        <SymbolPicker
          emoji={picker === "emoji"}
          load={() => invoke("symbol_list", { emoji: picker === "emoji" })}
          pick={(value) =>
            edit((at, range) => (range ? { kind: "replace", ...range, text: value } : { kind: "insert", at, text: value }))
          }
          close={() => setPicker(null)}
        />
      )}

      {presenting && document && (
        <Reader
          mode={presenting}
          title={snapshot.tabs.find((t) => t.id === document.id)?.name ?? "Untitled"}
          pages={laid}
          pictures={pictures.current}
          close={() => setPresenting(null)}
        />
      )}
      {newTable && document && <TableDialog insert={insertTable} close={() => setNewTable(false)} />}
      {templates && <TemplateDialog create={createFromTemplate} close={() => setTemplates(false)} />}
      {part && document && (
        <PartDialog
          part={part}
          lists={lists(parseData(dataInfo?.text ?? null).data)}
          insert={(code) => insertAtCaret("part", { code })}
          close={() => setPart(null)}
        />
      )}
      {sharing && document && (
        <BlocksDialog
          insert={(name) => insertAtCaret("block_insert", { name })}
          changed={refreshData}
          close={() => setSharing(false)}
        />
      )}
      {exporting && document && <ExportDialog choose={exportAs} close={() => setExporting(false)} />}
      {publishing && document && (
        <PublishDialog
          id={document.id}
          name={snapshot.tabs.find((t) => t.id === document.id)?.name.replace(/\.typ$/, "") ?? ""}
          secret={publishSecret}
          keepData={(text) => run(async () => void (await invoke("save_data", { id: document.id, text })))}
          close={() => setPublishing(false)}
        />
      )}
      {connecting && (
        <ConnectionsDialog
          close={() => {
            setConnecting(false);
            setConnectionsChanged((n) => n + 1);
          }}
        />
      )}
      {packing && document && <ExportReportDialog id={document.id} close={() => setPacking(false)} />}
      {help && <HelpDialog close={() => setHelp(false)} />}

      {setup && document && (
        <PageSetupDialog
          setup={setup.setup}
          section={setup.section}
          close={() => setSetup(null)}
          apply={(next) =>
            onDocument("set_page_setup", { setup: next, section: setup.section, cursor: cursors.current.get(id) ?? 0 })
          }
        />
      )}

      <div
        className={["work", sideBySide && "across", grid && "grid"].filter(Boolean).join(" ")}
        style={{ "--grid": `${gridStep * RULER_CM * scale}px` } as CSSProperties}
      >
        <WindowRail layout={layout} toggle={panel} />
        <DockColumn side="left" {...panels} />
        <div className="center">
          <div className="tabs" role="tablist" aria-label="Documents">
            {snapshot.tabs.map((tab) => (
              <div key={tab.id} className={tab.id === id ? "tab current" : "tab"}>
                <button role="tab" aria-selected={tab.id === id} title={tab.path ?? "Not saved yet"} onClick={() => call("activate", { id: tab.id })}>
                  {tab.name}
                  {tab.dirty ? " *" : ""}
                </button>
                <button aria-label={`Close ${tab.name}`} title="Close" onClick={() => call("close", { id: tab.id, which: "one" })}>
                  <X size={13} />
                </button>
              </div>
            ))}
            <button aria-label="New document" title="New document" onClick={() => command("new")}>
              <Plus size={14} />
            </button>
          </div>
          {picture && view === "design" && "picture" in picture && (
            <PictureBar
              title="Picture"
              inline={picture.picture.inline}
              align={picture.picture.align}
              size={picture.picture.width ?? "Natural size"}
              reset={
                picture.picture.width === null && picture.picture.height === null
                  ? null
                  : () => changePicture({ op: "change", at: picture.from, picture: { ...picture.picture, width: null, height: null } })
              }
              place={(patch) => changePicture({ op: "change", at: picture.from, picture: { ...picture.picture, ...patch } })}
              remove={() => changePicture({ op: "remove", at: picture.from })}
            />
          )}
          {picture && view === "design" && "shape" in picture && picture.shape.kind !== "divider" && (
            <PictureBar
              title="Shape"
              inline={picture.shape.inline}
              align={picture.shape.align}
              place={(patch) => changeShape(picture.from, { ...picture.shape, ...patch })}
              remove={() => onDocument("component", { op: { op: "remove", at: picture.from, keep: false } })}
            />
          )}

          {table && view === "design" && !picture && <TableBar table={table} change={changeTable} selection={across.current} />}

          {missing.length > 0 && document && (
            <PackageBar missing={missing} busy={downloading} download={downloadPackages} />
          )}

          {region && document && (
            <HeaderBar
              region={region}
              regions={headers.regions}
              section={laid[editing]?.section ?? 0}
              variants={(first, even) => reshape({ op: "set", first, even })}
              link={(on, first, even) => reshape(on ? { op: "remove" } : { op: "set", first, even })}
              insert={number}
              remove={() => onDocument("header", { op: { op: "remove" }, section: 0, cursor: 0 })}
              close={() => leave()}
            />
          )}

          {finding && document && view === "design" && (
            <FindBar
              id={id}
              text={document.text}
              selection={lines.current}
              pages={pages.length}
              show={(match) => select(match.from, match.to)}
              replace={replaceText}
              goToPage={(number) => {
                const first = pages[number - 1]?.glyphs[0];
                if (first) place(first.start);
              }}
              close={() => setFinding(false)}
            />
          )}
        {!document ? (
          <main className="welcome">
            <h1>No document is open</h1>
            <p>
              <button onClick={() => command("new")}>New document</button>{" "}
              <button onClick={() => command("open")}>Open…</button>{" "}
              <button onClick={() => command("fromTemplate")}>New from template…</button>
            </p>
            {snapshot.recent.length > 0 && <h2>Recent</h2>}
            {snapshot.recent.map((path) => (
              <button key={path} className="recent" onClick={() => call("open", { path })}>
                {path}
              </button>
            ))}
          </main>
        ) : view === "design" ? (
          <RulerFrame
            shown={rulers}
            page={rulerPage}
            size={rulerSize}
            scale={scale}
            margins={rulerSize ? margins(rulerSize, headers) : null}
            indents={table ? null : { left: measure("left"), right: measure("right"), first: measure("first") }}
            snapper={snapper}
            set={setMarker}
            pull={(axis, event) => dragGuide(axis, placed[axis].length, event)}
          >
          <DesignView
            key={id}
            pages={pages}
            pictures={pictures.current}
            source={source}
            cursor={cursor}
            anchor={anchor}
            zoom={zoom}
            locked={failed > 0}
            select={select}
            edit={edit}
            fragment={fragment}
            level={(by) => arrange({ op: "level", by })}
            symbols={symbols}
            guides={guides}
            snapper={snapper}
            grabGuide={grabGuide}
            review={[
              ...(proofed?.language ?? [])
                .filter((f) => !ignored.has(findingKey(f)))
                .map((f) => ({
                  key: `proof ${f.from}`,
                  kind: f.spelling ? ("misspelt" as const) : ("doubtful" as const),
                  from: f.from,
                  to: f.to,
                })),
              ...comments
                .filter((c) => showMarkup && !c.resolved && bySomeone(c, from))
                .map((c) => ({ key: `comment ${c.id}`, kind: "commented" as const, from: c.from, to: c.to })),
              ...tracked.changes.filter((c) => showMarkup && (!from || c.author === from)).map((c) => ({
                key: `change ${c.id}`,
                kind: c.deletion ? ("deleted" as const) : ("inserted" as const),
                from: c.from,
                to: c.to,
              })),
            ]}
            activeReview={
              activeChange !== null ? `change ${activeChange}` : activeComment !== null ? `comment ${activeComment}` : null
            }
            openReview={(key) => {
              const [what, id] = key.split(" ");
              if (what === "proof") return;
              setActiveComment(what === "comment" ? Number(id) : null);
              setActiveChange(what === "change" ? Number(id) : null);
              panel(what === "comment" ? "comments" : "changes", true);
            }}
            band={region && laid[editing] ? { page: editing, ...band(laid[editing], headers, kindOf(region)) } : null}
            doubleClick={doubleClick}
            leave={region ? () => leave() : null}
            picture={picture}
            cellKey={cellKey}
            copyCells={copyCells}
            pasteMenu={() => void pasteFromClipboard(false)}
            percent={table?.percent ?? 100}
            changeTable={changeTable}
            resizeTable={(op) => onDocument("table", { op })}
            resize={(dx, dy, max) => {
              if (!picture) return;
              if ("shape" in picture) {
                return void changeShape(picture.from, reshaped(picture.shape, picture.width, picture.height, dx, dy, max));
              }
              if ("code" in picture) {
                const cm = (points: number) => Math.min(25, Math.max(0.5, Math.round((points / CM) * 10) / 10));
                const width = cm(dragged(picture.width, dx, max));
                const height = picture.code.kind === "qr" ? width : cm(dragged(picture.height, dy, max));
                return void onDocument("code", { op: { op: "change", at: picture.from, code: { ...picture.code, width, height } } });
              }
              if (!("picture" in picture)) return;
              changePicture({
                op: "change",
                at: picture.from,
                picture: resized(picture.picture, picture.width, picture.height, dragged(picture.width, dx, max)),
              });
            }}
          />
          </RulerFrame>
        ) : (
          <SourceView
            key={id}
            id={id}
            readOnly={viewing}
            text={document.text}
            revision={revision}
            cursor={cursor}
            diagnostics={diagnostics}
            onCursor={place}
            onChange={(text) => {
              typing.current += 1;
              const target = document.id;
              run(() => invoke<Snapshot>("set_source", { id: target, text }), true);
            }}
          />
        )}
        </div>
        <DockColumn side="right" {...panels} />
      </div>
      <FloatingPanels {...panels} />

      {notice && (
        <aside role="alert">
          {notice}
          <button aria-label="Dismiss" onClick={() => setNotice("")}>
            <X size={13} />
          </button>
        </aside>
      )}

      <footer>
        <span>Page {pages.length ? (view === "design" ? caretAt(pages, source, cursor).page + 1 : 1) : 0} of {pages.length}</span>
        <button className="status" onClick={() => panel("diagnostics", true)}>
          {failed ? `${failed} ${failed === 1 ? "error" : "errors"}` : "Ready"}
        </button>
        {wordCounts && <span title={countDetail(wordCounts)}>{countText(wordCounts)}</span>}
        {viewing && <span>Viewing: changes are off</span>}
        {speaking && <button className="status" onClick={silence}>Reading aloud: stop</button>}
        {tracked.on && <span>Tracking text changes (formatting and objects are not tracked)</span>}
        <span>{refresh === null ? "" : `Refresh ${refresh} ms`}</span>
        <span className="end">
          <button onClick={() => command("fitWidth")} disabled={view !== "design"}>
            Fit width
          </button>
          <button aria-label="Zoom out" onClick={() => setZoom((z) => clamp(z - 25, 25, 400))}>
            <Minus size={13} />
          </button>
          <button title="Reset zoom" onClick={() => setZoom(100)}>
            {zoom}%
          </button>
          <button aria-label="Zoom in" onClick={() => setZoom((z) => clamp(z + 25, 25, 400))}>
            <Plus size={13} />
          </button>
        </span>
      </footer>
    </div>
  );
}
