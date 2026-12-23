import { describe, expect, it } from "vitest";
import type { Glyph } from "./caret";
import { boxes, everything, marks, paragraphAt, wordAt, wordMove } from "./selection";

const text = "ab cd\n\nef";
const source = new TextEncoder().encode(text);
const glyph = (start: number, x: number, y: number): Glyph => ({ x, y, width: 5, size: 10, start, end: start + 1 });
const pages = [{ glyphs: [...[0, 1, 2, 3, 4].map((i) => glyph(i, 10 + i * 5, 20)), glyph(7, 10, 40), glyph(8, 15, 40)] }];

describe("selection", () => {
  it("highlights each selected line once", () => {
    expect(boxes(pages[0], { from: 1, to: 8 })).toMatchObject([
      { x: 15, width: 20 },
      { x: 10, width: 5 },
    ]);
  });

  it("finds words and paragraphs", () => {
    expect(wordAt(pages, source, 4)).toEqual({ from: 3, to: 5 });
    expect(paragraphAt(pages, source, 1)).toEqual({ from: 0, to: 5 });
    expect(paragraphAt(pages, source, 8)).toEqual({ from: 7, to: 9 });
    expect(everything(pages)).toEqual({ from: 0, to: 9 });
  });

  it("marks spaces and paragraph ends", () => {
    expect(marks(pages[0], source).map((m) => m.text)).toEqual(["·", "¶", "¶"]);
  });

  it("moves by word", () => {
    expect(wordMove(pages, source, 0, "right")).toBe(2);
    expect(wordMove(pages, source, 2, "right")).toBe(5);
    expect(wordMove(pages, source, 5, "left")).toBe(3);
  });
});
