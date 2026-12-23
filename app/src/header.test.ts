import { describe, expect, it } from "vitest";
import type { Page } from "./api";
import { editable, marginAt, shownOn } from "./header";

const regions = [
  { name: "header", from: 10, to: 13 },
  { name: "header-first", from: 20, to: 20 },
];
const headers = { regions, top: null, bottom: null, left: null };
const glyph = (start: number) => ({ x: 70, y: 40, width: 5, size: 11, start, end: start + 1 });
const page: Page = { width: 595, height: 842, hash: "", svg: null, glyphs: [glyph(10), glyph(50)] };

describe("headers", () => {
  it("shows the first page its own header", () => {
    expect(shownOn(regions, "header", 0)?.name).toBe("header-first");
    expect(shownOn(regions, "header", 1)?.name).toBe("header");
    expect(marginAt(page, headers, 20)).toBe("header");
    expect(marginAt(page, headers, 400)).toBeNull();
  });

  it("offers only the text being edited", () => {
    const starts = (pages: Page[]) => pages.map((p) => p.glyphs.map((g) => g.start));
    expect(starts(editable([page, page], headers, undefined, 0))).toEqual([[50], [50]]);
    expect(starts(editable([page, page], headers, regions[0], 1))).toEqual([[], [10]]);
    expect(starts(editable([page], headers, regions[1], 0))).toEqual([[20]]);
  });
});
