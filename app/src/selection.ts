/** Selection geometry and word or paragraph ranges. Offsets are UTF-8 bytes. */
import { move, type PageGlyphs } from "./caret";

export interface Range {
  from: number;
  to: number;
}

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** One highlight box per selected line of a page. */
export function boxes(page: PageGlyphs, { from, to }: Range): Box[] {
  const rows = new Map<number, Box>();
  for (const g of page.glyphs) {
    if (g.start < from || g.end > to) continue;
    const key = Math.round(g.y * 10);
    const row = rows.get(key);
    if (!row) {
      rows.set(key, { x: g.x, y: g.y - g.size * 0.85, width: g.width, height: g.size * 1.15 });
      continue;
    }
    const right = Math.max(row.x + row.width, g.x + g.width);
    row.x = Math.min(row.x, g.x);
    row.width = right - row.x;
  }
  return [...rows.values()];
}

export interface Mark {
  x: number;
  y: number;
  size: number;
  text: "·" | "¶" | "↵";
}

/** Spaces, line breaks and paragraph ends of a page, for Show formatting symbols. */
export function marks(page: PageGlyphs, source: Uint8Array): Mark[] {
  const found: Mark[] = [];
  for (const g of page.glyphs) {
    const own = decode(source.slice(g.start, g.end));
    if (own === " ") found.push({ x: g.x + g.width / 2, y: g.y, size: g.size, text: "·" });
    // What follows, past any closing marks of formatting.
    const rest = decode(source.slice(g.end, g.end + 80)).replace(/^[\]*_]+/, "");
    const text = /^[ \t]*\\(\s|$)/.test(rest)
      ? "↵"
      : /^[ \t\r]*(\n[ \t\r]*(\n|[-+=\]#]|\d+\.|$)|\]|$)/.test(rest)
        ? "¶"
        : null;
    if (text) found.push({ x: g.x + g.width + g.size * 0.3, y: g.y, size: g.size, text });
  }
  return found;
}

/** From the first to the last editable character of the document. */
export function everything(pages: PageGlyphs[]): Range | null {
  const glyphs = pages.flatMap((p) => p.glyphs);
  if (!glyphs.length) return null;
  return {
    from: Math.min(...glyphs.map((g) => g.start)),
    to: Math.max(...glyphs.map((g) => g.end)),
  };
}

const decode = (bytes: Uint8Array) => new TextDecoder().decode(bytes);
const isWord = (text: string) => /[\p{L}\p{N}\p{M}]/u.test(text);

/** The character the caret passes when it moves one step, and where it lands. */
function step(pages: PageGlyphs[], source: Uint8Array, at: number, direction: "left" | "right") {
  const next = move(pages, source, at, direction);
  const passed = decode(source.slice(Math.min(at, next), Math.max(at, next)));
  return { next, word: next !== at && isWord(passed), moved: next !== at };
}

/** The start of the previous word or the end of the next one. */
export function wordMove(pages: PageGlyphs[], source: Uint8Array, offset: number, direction: "left" | "right"): number {
  let at = offset;
  let inWord = false;
  for (;;) {
    const { next, word, moved } = step(pages, source, at, direction);
    if (!moved || (inWord && !word)) return at;
    inWord ||= word;
    at = next;
  }
}

/** The word around an offset, for a double click. */
export function wordAt(pages: PageGlyphs[], source: Uint8Array, offset: number): Range {
  const reach = (direction: "left" | "right") => {
    let at = offset;
    for (;;) {
      const { next, word } = step(pages, source, at, direction);
      if (!word) return at;
      at = next;
    }
  };
  return { from: reach("left"), to: reach("right") };
}

/** The paragraph around an offset, for a triple click. */
export function paragraphAt(pages: PageGlyphs[], source: Uint8Array, offset: number): Range | null {
  const encode = (text: string) => new TextEncoder().encode(text).length;
  const before = decode(source.slice(0, offset));
  const after = decode(source.slice(offset));
  const blank = /\n[ \t\r]*\n/g;
  let start = 0;
  for (const match of before.matchAll(blank)) start = encode(before.slice(0, match.index + match[0].length));
  const next = after.search(blank);
  const end = next < 0 ? source.length : offset + encode(after.slice(0, next));
  const inside = pages.map((p) => ({ glyphs: p.glyphs.filter((g) => g.start >= start && g.end <= end) }));
  return everything(inside);
}
