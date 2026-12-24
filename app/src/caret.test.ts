import { describe, expect, it } from "vitest";
import { caretAt, hit, move, type Glyph, type PageGlyphs } from "./caret";
import { pastEnd } from "./caret";

const glyph = (start: number, x: number, y: number): Glyph => ({ x, y, width: 5, size: 10, start, end: start + 1 });
// Source "ab\n\ncd": two paragraphs.
const source = new TextEncoder().encode("ab\n\ncd");
const pages: PageGlyphs[] = [{ glyphs: [glyph(0, 10, 20), glyph(1, 15, 20), glyph(4, 10, 40), glyph(5, 15, 40)] }];

describe("caret", () => {
  it("sits before a glyph or after the last one", () => {
    expect(caretAt(pages, source, 1)).toMatchObject({ x: 15, y: 20 });
    expect(caretAt(pages, source, 2)).toMatchObject({ x: 20, y: 20 });
  });

  it("is placed below the text for an empty paragraph", () => {
    const text = new TextEncoder().encode("ab\n\n");
    const caret = caretAt([{ glyphs: pages[0].glyphs.slice(0, 2) }], text, 4);
    expect(caret.x).toBe(10);
    expect(caret.y).toBeGreaterThan(20);
  });

  it("follows clicks and arrow keys", () => {
    expect(hit(pages, 0, 16, 38)).toBe(5);
    expect(hit(pages, 0, 100, 18)).toBe(2);
    expect(move(pages, source, 2, "right")).toBe(4);
    expect(move(pages, source, 1, "down")).toBe(5);
    expect(move(pages, source, 5, "up")).toBe(1);
    expect(move(pages, source, 5, "home")).toBe(4);
    expect(move(pages, source, 4, "end")).toBe(6);
  });

  it("returns nothing on a page without text", () => {
    expect(hit([{ glyphs: [] }], 0, 1, 1)).toBeNull();
  });
});

describe("an empty list item", () => {
  it("puts the caret on its own line", () => {
    const pages = [{ glyphs: [{ x: 20, y: 30, width: 5, size: 10, start: 2, end: 3 }] }];
    const caret = caretAt(pages, new TextEncoder().encode("- a\n- "), 6);
    expect([caret.x, caret.y]).toEqual([20, 43]);
  });
});

it("the caret on an empty page after a break is on that page", () => {
  const source = new TextEncoder().encode("a\n\n#pagebreak()\n\n");
  const glyph = { x: 70, y: 82, width: 6, size: 11, start: 0, end: 1 };
  const caret = caretAt([{ glyphs: [glyph] }, { glyphs: [] }], source, source.length);
  expect(caret).toMatchObject({ page: 1, x: 70, y: 82 });
});


describe("the empty paragraph at the end", () => {
  const pages = [{ glyphs: [{ x: 70, y: 100, width: 5, size: 11, start: 9, end: 10 }] }];
  const source = new TextEncoder().encode("#block()[a]\n\n");

  it("is reached by a click below the last line, or the down arrow", () => {
    expect(pastEnd(pages, source, 0, 200)).toBe(source.length);
    expect(pastEnd(pages, source, 0, 102)).toBeNull();
    expect(move(pages, source, 10, "down")).toBe(source.length);
  });

  it("is not offered when the text ends without one", () => {
    expect(pastEnd(pages, new TextEncoder().encode("#block()[a]"), 0, 200)).toBeNull();
  });
});
