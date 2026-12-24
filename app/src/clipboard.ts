/** Converts fragments to and from what other applications put on the clipboard. */

export interface Run {
  text: string;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  link?: string | null;
  /** Properties beyond the basic ones, kept when copying inside TypeSmith. */
  styles?: Record<string, string>;
}

export interface Block {
  kind: "paragraph" | "heading" | "bullet" | "number";
  level?: number;
  runs: Run[];
}

export function toText(blocks: Block[]): string {
  return blocks
    .map((block, index) => {
      const marker = block.kind === "bullet" ? "• " : block.kind === "number" ? "- " : "";
      const list = (b?: Block) => b?.kind === "bullet" || b?.kind === "number";
      const gap = index === 0 ? "" : list(block) && list(blocks[index - 1]) ? "\n" : "\n\n";
      return gap + marker + block.runs.map((r) => r.text).join("");
    })
    .join("");
}

const escape = (text: string) =>
  text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

function runHtml(run: Run): string {
  let html = escape(run.text).replaceAll("\n", "<br>");
  if (run.italic) html = `<i>${html}</i>`;
  if (run.bold) html = `<b>${html}</b>`;
  if (run.underline) html = `<u>${html}</u>`;
  const styles = run.styles ?? {};
  if (Object.keys(styles).length) {
    if ("strike" in styles) html = `<s>${html}</s>`;
    if ("super" in styles) html = `<sup>${html}</sup>`;
    if ("sub" in styles) html = `<sub>${html}</sub>`;
    const css = [
      styles.fill && `color:${styles.fill}`,
      "highlight" in styles && `background-color:${styles.highlight || "#ffff00"}`,
      styles.size && `font-size:${styles.size}pt`,
      styles.font && `font-family:'${styles.font}'`,
    ].filter(Boolean);
    html = `<span style="${escape(css.join(";"))}" data-typesmith="${escape(JSON.stringify(styles))}">${html}</span>`;
  }
  return run.link ? `<a href="${escape(run.link)}">${html}</a>` : html;
}

export function toHtml(blocks: Block[]): string {
  let html = "";
  let list = "";
  const close = () => {
    if (list) html += `</${list}>`;
    list = "";
  };
  for (const block of blocks) {
    const inner = block.runs.map(runHtml).join("");
    const wanted = block.kind === "bullet" ? "ul" : block.kind === "number" ? "ol" : "";
    if (wanted !== list) {
      close();
      if (wanted) html += `<${wanted}>`;
      list = wanted;
    }
    const tag = wanted ? "li" : block.kind === "heading" ? `h${block.level || 1}` : "p";
    // A lone paragraph is a piece of a line, not a paragraph of its own.
    html += blocks.length === 1 && tag === "p" ? `<span>${inner}</span>` : `<${tag}>${inner}</${tag}>`;
  }
  close();
  return html;
}

const skipped = new Set(["SCRIPT", "STYLE", "HEAD", "META", "TITLE", "TEMPLATE"]);
const blockTags = new Set([
  "P", "DIV", "LI", "UL", "OL", "H1", "H2", "H3", "H4", "H5", "H6", "TR", "TABLE",
  "BLOCKQUOTE", "PRE", "SECTION", "ARTICLE", "HEADER", "FOOTER", "BODY",
]);

type Style = Omit<Run, "text">;

function readStyles(json: string): Record<string, string> | undefined {
  try {
    const found = Object.entries(JSON.parse(json) as Record<string, unknown>);
    return Object.fromEntries(found.filter((e): e is [string, string] => typeof e[1] === "string"));
  } catch {
    return undefined;
  }
}

/** Keeps headings, lists, bold, italic, underline and links. */
export function fromHtml(html: string): Block[] {
  const parsed = new DOMParser().parseFromString(html, "text/html");
  const blocks: Block[] = [];
  let current: Block | null = null;
  let next: Pick<Block, "kind" | "level"> = { kind: "paragraph" };

  const push = (text: string, style: Style) => {
    if (!current) {
      if (!text.trim()) return;
      current = { ...next, runs: [] };
      blocks.push(current);
    }
    const last = current.runs.at(-1);
    const same =
      last &&
      !!last.bold === !!style.bold &&
      !!last.italic === !!style.italic &&
      !!last.underline === !!style.underline &&
      (last.link ?? null) === (style.link ?? null) &&
      JSON.stringify(last.styles ?? {}) === JSON.stringify(style.styles ?? {});
    if (same) last.text += text;
    else current.runs.push({ text, ...style });
  };

  const walk = (node: Node, inherited: Style, pre: boolean) => {
    if (node.nodeType === 3) {
      const text = node.textContent ?? "";
      push(pre ? text : text.replace(/[ \t\r\n]+/g, " "), inherited);
      return;
    }
    if (node.nodeType !== 1) return;
    const element = node as HTMLElement;
    const tag = element.tagName;
    const css = element.getAttribute("style") ?? "";
    // Word writes the bullet or number of a list item as text of its own.
    if (skipped.has(tag) || /mso-list:\s*ignore/i.test(css)) return;
    if (tag === "BR") {
      push("\n", inherited);
      return;
    }
    const style = { ...inherited };
    const own = element.getAttribute("data-typesmith");
    // The engine checks every value before writing it into the document.
    if (own) style.styles = readStyles(own);
    const weight = /font-weight:\s*([a-z0-9]+)/i.exec(css)?.[1];
    if (tag === "B" || tag === "STRONG") style.bold = true;
    if (weight) style.bold = weight === "bold" || weight === "bolder" || Number(weight) >= 600;
    if (tag === "I" || tag === "EM" || /font-style:\s*italic/i.test(css)) style.italic = true;
    if (tag === "U" || /text-decoration[^;]*underline/i.test(css)) style.underline = true;
    const href = tag === "A" ? element.getAttribute("href") : null;
    if (href && /^(https?:|mailto:)/i.test(href)) {
      style.link = href;
      delete style.underline;
    }

    const isBlock = blockTags.has(tag);
    const outer = next;
    if (isBlock) {
      current = null;
      const heading = /^H([1-6])$/.exec(tag);
      if (heading) {
        next = { kind: "heading", level: Number(heading[1]) };
        delete style.bold;
      } else if (tag === "LI") {
        next = { kind: element.parentElement?.tagName === "OL" ? "number" : "bullet" };
      } else if (/mso-list:/i.test(css)) {
        const marker = element.querySelector('[style*="mso-list:Ignore" i], [style*="mso-list: Ignore" i]');
        next = { kind: /^\s*[0-9a-z]+[.)]/i.test(marker?.textContent ?? "") ? "number" : "bullet" };
      }
    }
    for (const child of element.childNodes) walk(child, style, pre || tag === "PRE");
    if (isBlock) {
      current = null;
      next = outer;
    }
  };

  walk(parsed.body, {}, false);
  for (const block of blocks) {
    const first = block.runs[0];
    const last = block.runs.at(-1)!;
    first.text = first.text.replace(/^ +/, "");
    last.text = last.text.replace(/[ \n]+$/, "");
    block.runs = block.runs.filter((r) => r.text);
  }
  return blocks.filter((b) => b.runs.length);
}

/** A side of a cell. */
type Side = "top" | "right" | "bottom" | "left";
const SIDES: Side[] = ["top", "right", "bottom", "left"];

export interface ClipLine {
  /** In points. */
  width: number;
  color: string;
  style: "solid" | "dashed" | "dotted";
}

export interface ClipCell {
  row: number;
  column: number;
  rows: number;
  columns: number;
  blocks: Block[];
  fill?: string | null;
  align?: string | null;
  vertical?: string | null;
  borders?: Partial<Record<Side, ClipLine | null>>;
}

/** A block of table cells, as copied. */
export interface TableClip {
  rows: number;
  columns: number;
  /** Relative column widths, empty when unknown. */
  widths: number[];
  cells: ClipCell[];
}

/** One line per row and a tab between cells, quoted as spreadsheets do. */
export function clipText(clip: TableClip): string {
  const grid = Array.from({ length: clip.rows }, () => Array<string>(clip.columns).fill(""));
  for (const cell of clip.cells) {
    const text = cell.blocks.map((b) => b.runs.map((r) => r.text).join("")).join("\n");
    grid[cell.row][cell.column] = /[\t\n"]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
  }
  return grid.map((row) => row.join("\t")).join("\n");
}

const CSS_VERTICAL: Record<string, string> = { top: "top", horizon: "middle", bottom: "bottom" };

export function clipHtml(clip: TableClip): string {
  const inner = (blocks: Block[]) => blocks.map((b) => b.runs.map(runHtml).join("")).join("<br>");
  const cell = (c: ClipCell) => {
    const css = SIDES.flatMap((side) => {
      const line = c.borders?.[side];
      return line ? [`border-${side}:${line.width}pt ${line.style} ${line.color}`] : [];
    });
    const attributes = [
      c.columns > 1 && `colspan="${c.columns}"`,
      c.rows > 1 && `rowspan="${c.rows}"`,
      c.fill && `bgcolor="${escape(c.fill)}"`,
      c.align && `align="${escape(c.align)}"`,
      c.vertical && `valign="${CSS_VERTICAL[c.vertical] ?? "top"}"`,
      css.length && `style="${escape(css.join(";"))}"`,
    ].filter(Boolean);
    return `<td${attributes.map((a) => ` ${a}`).join("")}>${inner(c.blocks)}</td>`;
  };
  const rows = Array.from({ length: clip.rows }, (_, row) => {
    const cells = clip.cells.filter((c) => c.row === row).sort((a, b) => a.column - b.column);
    return `<tr>${cells.map(cell).join("")}</tr>`;
  });
  const data = escape(JSON.stringify(clip));
  return `<table data-typesmith-cells="${data}" style="border-collapse:collapse">${rows.join("")}</table>`;
}

/** `#rrggbb` from the ways HTML writes a colour. */
function hex(value: string | null | undefined): string | null {
  const text = value?.trim().toLowerCase() ?? "";
  if (/^#[0-9a-f]{6}$/.test(text)) return text;
  const short = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/.exec(text);
  if (short) return `#${short.slice(1).map((c) => c + c).join("")}`;
  const rgb = /^rgb\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)\s*\)$/.exec(text);
  if (rgb) return `#${rgb.slice(1).map((n) => Math.min(255, Number(n)).toString(16).padStart(2, "0")).join("")}`;
  const named: Record<string, string> = {
    black: "#000000", windowtext: "#000000", white: "#ffffff", red: "#ff0000",
    green: "#008000", blue: "#0000ff", yellow: "#ffff00", gray: "#808080", silver: "#c0c0c0",
  };
  return named[text] ?? null;
}

function property(css: string, name: string): string | undefined {
  // The last one given wins.
  return [...css.matchAll(new RegExp(`(?:^|;)\\s*${name}\\s*:\\s*([^;]+)`, "gi"))].at(-1)?.[1].trim();
}

function borderLine(value: string | undefined): ClipLine | null {
  if (!value || /\b(none|hidden)\b/i.test(value)) return null;
  const width = /([\d.]+)(pt|px)/i.exec(value);
  const color = hex(/(#[0-9a-f]{3,6}|rgb\([^)]*\)|windowtext|black|white|red|green|blue|yellow|gray|silver)/i.exec(value)?.[1]);
  const points = width ? Number(width[1]) * (width[2] === "px" ? 0.75 : 1) : 0.75;
  if (!points) return null;
  const style = /dashed/i.test(value) ? "dashed" : /dotted/i.test(value) ? "dotted" : "solid";
  return { width: Math.min(20, Math.max(0.25, points)), color: color ?? "#000000", style };
}

/**
 * Gives elements the rules of the class and element selectors in the page's
 * style sheets, which is how Excel states its formatting.
 */
function inlineStyles(document: Document) {
  for (const sheet of document.querySelectorAll("style")) {
    const text = (sheet.textContent ?? "").replace(/<!--|-->|\/\*[\s\S]*?\*\//g, "");
    for (const [, selectors, rules] of text.matchAll(/([^{}]+)\{([^}]*)\}/g)) {
      for (const selector of selectors.split(",").map((s) => s.trim())) {
        if (!/^(td|\.[\w-]+)$/.test(selector)) continue;
        for (const element of document.querySelectorAll(selector)) {
          // The element's own style comes last, so that it wins.
          element.setAttribute("style", `${rules};${element.getAttribute("style") ?? ""}`);
        }
      }
    }
  }
}

function cellContent(cell: Element): Block[] {
  const copy = cell.cloneNode(true) as Element;
  for (const element of [copy, ...copy.querySelectorAll("*")]) {
    const css = element.getAttribute("style") ?? "";
    const color = hex(element.getAttribute("color") ?? property(css, "color"));
    const struck = /line-through/i.test(css) || ["S", "STRIKE", "DEL"].includes(element.tagName);
    if (element.hasAttribute("data-typesmith")) continue;
    const styles: Record<string, string> = {};
    if (color && color !== "#000000") styles.fill = color;
    if (struck) styles.strike = "";
    if (Object.keys(styles).length) element.setAttribute("data-typesmith", JSON.stringify(styles));
  }
  const style = copy.getAttribute("style") ?? "";
  const whole = copy.getAttribute("data-typesmith");
  const span = cell.ownerDocument.createElement("span");
  span.setAttribute("style", style);
  if (whole) span.setAttribute("data-typesmith", whole);
  span.append(...copy.childNodes);
  return fromHtml(span.outerHTML);
}

/** The cells of HTML that is one table and nothing else. */
export function clipFromHtml(html: string): TableClip | null {
  const parsed = new DOMParser().parseFromString(html, "text/html");
  const table = parsed.querySelector("table");
  if (!table) return null;
  const own = table.getAttribute("data-typesmith-cells");
  if (own) {
    try {
      // The engine checks every value before writing it into the document.
      return JSON.parse(own) as TableClip;
    } catch {
      return null;
    }
  }
  const outside = parsed.body.cloneNode(true) as Element;
  for (const element of outside.querySelectorAll("table, style, script")) element.remove();
  if (outside.textContent?.trim()) return null;
  inlineStyles(parsed);

  const rows = [...table.querySelectorAll("tr")].filter((r) => r.closest("table") === table);
  const taken = rows.map(() => new Set<number>());
  const cells: ClipCell[] = [];
  let columns = 0;
  rows.forEach((tr, row) => {
    let column = 0;
    for (const td of [...tr.children].filter((c) => c.tagName === "TD" || c.tagName === "TH")) {
      while (taken[row].has(column)) column += 1;
      const span = (name: string, most: number) =>
        Math.max(1, Math.min(most, Number(td.getAttribute(name)) || 1));
      const down = span("rowspan", rows.length - row);
      const across = span("colspan", 20);
      for (let r = row; r < row + down; r++) for (let c = column; c < column + across; c++) taken[r].add(c);
      const css = td.getAttribute("style") ?? "";
      const align = (td.getAttribute("align") ?? property(css, "text-align"))?.toLowerCase();
      const vertical = (td.getAttribute("valign") ?? property(css, "vertical-align"))?.toLowerCase();
      const background = property(css, "background-color") ?? property(css, "background")?.split(" ")[0];
      const borders: ClipCell["borders"] = {};
      for (const side of SIDES) {
        const line = borderLine(property(css, `border-${side}`) ?? property(css, "border"));
        if (line) borders[side] = line;
      }
      const fill = hex(td.getAttribute("bgcolor") ?? background);
      cells.push({
        row,
        column,
        rows: down,
        columns: across,
        blocks: cellContent(td),
        // A spreadsheet states its defaults on every cell; those are left out.
        fill: fill === "#ffffff" ? null : fill,
        align: align === "center" || align === "right" ? align : null,
        vertical: vertical === "middle" ? "horizon" : vertical === "top" ? "top" : null,
        borders,
      });
      column += across;
      columns = Math.max(columns, column);
    }
  });
  if (!cells.length || columns > 20 || rows.length > 200) return null;
  const widths: number[] = [];
  for (const col of table.querySelectorAll("col")) {
    const width = parseFloat(col.getAttribute("width") ?? property(col.getAttribute("style") ?? "", "width") ?? "");
    for (let i = 0; i < (Number(col.getAttribute("span")) || 1); i++) widths.push(width);
  }
  const known = widths.length === columns && widths.every((w) => w > 0);
  return { rows: rows.length, columns, widths: known ? widths : [], cells };
}

/** The cells of plain text with tabs in it. */
export function clipFromText(text: string): TableClip | null {
  if (!text.includes("\t")) return null;
  const rows: string[][] = [[]];
  const source = text.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  // A quoted value may hold tabs, lines and doubled quotes.
  const value = /("(?:[^"]|"")*"(?=[\t\n]|$)|[^\t\n]*)([\t\n]|$)/y;
  for (let found = value.exec(source); found; found = value.exec(source)) {
    const [, raw, after] = found;
    const quoted = raw.length > 1 && raw.startsWith('"') && raw.endsWith('"');
    rows.at(-1)!.push(quoted ? raw.slice(1, -1).replaceAll('""', '"') : raw);
    if (after === "\n") rows.push([]);
    else if (!after) break;
  }
  const columns = Math.max(...rows.map((r) => r.length));
  if (columns > 20 || rows.length > 200) return null;
  const cells = rows.flatMap((found, row) =>
    Array.from({ length: columns }, (_, column) => {
      const content = found[column] ?? "";
      const blocks: Block[] = content ? [{ kind: "paragraph", runs: [{ text: content }] }] : [];
      return { row, column, rows: 1, columns: 1, blocks };
    }),
  );
  return { rows: rows.length, columns, widths: [], cells };
}

/**
 * The cells to paste, or `null` to paste as ordinary text. A single cell counts
 * only when whole cells are selected.
 */
export function cellsToPaste(html: string, text: string, whole: boolean): TableClip | null {
  const clip = (html ? clipFromHtml(html) : null) ?? (html.includes("<table") ? null : clipFromText(text));
  return clip && (whole || clip.rows * clip.columns > 1) ? clip : null;
}
