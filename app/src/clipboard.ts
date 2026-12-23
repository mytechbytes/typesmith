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
