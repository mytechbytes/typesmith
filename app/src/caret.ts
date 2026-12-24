/** Caret geometry over the glyphs of the compiled pages. Offsets are UTF-8 bytes. */
export interface Glyph {
  x: number;
  y: number;
  width: number;
  size: number;
  start: number;
  end: number;
}

export interface PageGlyphs {
  glyphs: Glyph[];
}

export interface Caret {
  page: number;
  x: number;
  y: number;
  size: number;
}

interface Line {
  page: number;
  y: number;
  glyphs: Glyph[];
}

function lines(pages: PageGlyphs[]): Line[] {
  return pages.flatMap((page, index) => {
    const rows: Line[] = [];
    // Larger glyphs first, so that they set the baseline of their line.
    for (const glyph of [...page.glyphs].sort((a, b) => b.size - a.size)) {
      // Raised and lowered text belongs to the line it sits on.
      const row = rows.find((r) => Math.abs(r.y - glyph.y) < r.glyphs[0].size * 0.5);
      if (row) row.glyphs.push(glyph);
      else rows.push({ page: index, y: glyph.y, glyphs: [glyph] });
    }
    return rows.sort((a, b) => a.y - b.y);
  });
}

/** Every offset on a line that the caret can rest on, with its position. */
function stops(line: Line): { offset: number; x: number }[] {
  const found = new Map<number, number>();
  for (const g of line.glyphs) {
    found.set(g.start, Math.min(found.get(g.start) ?? Infinity, g.x));
  }
  const ends = new Map<number, number>();
  for (const g of line.glyphs) {
    ends.set(g.end, Math.max(ends.get(g.end) ?? -Infinity, g.x + g.width));
  }
  for (const [offset, x] of ends) if (!found.has(offset)) found.set(offset, x);
  return [...found].map(([offset, x]) => ({ offset, x })).sort((a, b) => a.offset - b.offset);
}

export function caretAt(pages: PageGlyphs[], source: Uint8Array, offset: number): Caret {
  const all = lines(pages);
  for (const edge of ["start", "end"] as const) {
    for (const line of all) {
      const match = line.glyphs.filter((g) => g[edge] === offset);
      if (match.length === 0) continue;
      const x =
        edge === "start"
          ? Math.min(...match.map((g) => g.x))
          : Math.max(...match.map((g) => g.x + g.width));
      return { page: line.page, x, y: line.y, size: match[0].size };
    }
  }
  // Typst lays out nothing for trailing spaces or empty paragraphs, so the
  // position is estimated from the text that precedes the caret.
  let previous: { line: Line; glyph: Glyph } | undefined;
  for (const line of all) {
    for (const glyph of line.glyphs) {
      if (glyph.end <= offset && (!previous || glyph.end > previous.glyph.end)) {
        previous = { line, glyph };
      }
    }
  }
  if (!previous) {
    const first = all[0];
    if (!first) return { page: 0, x: 70.9, y: 82, size: 11 };
    return { page: first.page, x: first.glyphs[0].x, y: first.y, size: first.glyphs[0].size };
  }
  const { line, glyph } = previous;
  const gap = new TextDecoder().decode(source.slice(glyph.end, offset));
  const left = Math.min(...line.glyphs.map((g) => g.x));
  const paragraphs = gap.match(/\n[ \t]*\n/g)?.length ?? 0;
  const trailing = gap.length - gap.trimEnd().length;
  // An empty page has no text of its own, so the caret goes where the page
  // before it starts.
  const breaks = gap.match(/#pagebreak\(/g)?.length ?? 0;
  if (breaks > 0 && line.page + breaks < pages.length) {
    const top = all.find((l) => l.page === line.page)!;
    return { page: line.page + breaks, x: left, y: top.y, size: glyph.size };
  }
  if (paragraphs > 0) {
    // Below the edge of the box that the text before was in.
    const edge = gap.includes("]") ? glyph.size : 0;
    return { page: line.page, x: left, y: line.y + paragraphs * glyph.size * 1.85 + edge, size: glyph.size };
  }
  // A line break, or a new list item that has no text yet.
  if (/\\\s*$/.test(gap) || /\n[ \t]*(-|\+|\d+\.)[ \t]*$/.test(gap)) {
    return { page: line.page, x: left, y: line.y + glyph.size * 1.3, size: glyph.size };
  }
  return { page: line.page, x: glyph.x + glyph.width + trailing * glyph.size * 0.25, y: line.y, size: glyph.size };
}

function nearest(line: Line, x: number): number {
  return stops(line).reduce((best, stop) => (Math.abs(stop.x - x) < Math.abs(best.x - x) ? stop : best)).offset;
}

/** Whether the text ends with an empty paragraph, which has nothing to click. */
function openEnd(source: Uint8Array): boolean {
  return /\n[ \t]*\r?\n[ \t]*$/.test(new TextDecoder().decode(source.slice(-64)));
}

/** The end of the document, for a click below everything that is laid out. */
export function pastEnd(pages: PageGlyphs[], source: Uint8Array, page: number, y: number): number | null {
  if (page !== pages.length - 1 || !openEnd(source)) return null;
  const last = lines(pages).findLast((line) => line.page === page);
  // Clear of the line, and of the edge of a box around it.
  return last && y > last.y + last.glyphs[0].size * 1.2 ? source.length : null;
}

/** The offset closest to a click, or null on a page without editable text. */
export function hit(pages: PageGlyphs[], page: number, x: number, y: number): number | null {
  let best: Line | undefined;
  let distance = Infinity;
  for (const line of lines(pages)) {
    if (line.page !== page) continue;
    const size = line.glyphs[0].size;
    const vertical = Math.abs(y - (line.y - size * 0.35));
    const left = Math.min(...line.glyphs.map((g) => g.x));
    const right = Math.max(...line.glyphs.map((g) => g.x + g.width));
    // Vertical distance decides; horizontal distance separates columns.
    const score = vertical * 4 + Math.max(left - x, x - right, 0);
    if (score < distance) [best, distance] = [line, score];
  }
  return best ? nearest(best, x) : null;
}

export type Direction = "left" | "right" | "up" | "down" | "home" | "end";

export function move(pages: PageGlyphs[], source: Uint8Array, offset: number, direction: Direction): number {
  const all = lines(pages);
  if (direction === "left" || direction === "right") {
    const offsets = [...new Set(all.flatMap((line) => stops(line).map((s) => s.offset)))].sort((a, b) => a - b);
    const next = direction === "left" ? offsets.findLast((o) => o < offset) : offsets.find((o) => o > offset);
    return next ?? offset;
  }
  const caret = caretAt(pages, source, offset);
  const index = all.findIndex((l) => l.page === caret.page && Math.abs(l.y - caret.y) < 0.1);
  if (direction === "home" || direction === "end") {
    if (index < 0) return offset;
    const row = stops(all[index]);
    return row[direction === "home" ? 0 : row.length - 1].offset;
  }
  let target: number;
  if (index >= 0) {
    target = index + (direction === "up" ? -1 : 1);
  } else {
    // The caret is on an empty line between laid-out lines.
    const after = all.findIndex((l) => l.page > caret.page || (l.page === caret.page && l.y > caret.y));
    const insertion = after < 0 ? all.length : after;
    target = direction === "up" ? insertion - 1 : insertion;
  }
  if (all[target]) return nearest(all[target], caret.x);
  return direction === "down" && openEnd(source) ? source.length : offset;
}
