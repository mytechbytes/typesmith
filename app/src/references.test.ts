import { describe, expect, it } from "vitest";
import { captionAt, numbered, shows, type Target } from "./references";

describe("notes", () => {
  it("numbers footnotes and endnotes apart", () => {
    const note = (from: number, kind: "foot" | "end") => ({ from, to: from + 1, kind, text: "" });
    const found = numbered([note(0, "foot"), note(2, "end"), note(4, "foot")]);
    expect(found.map((n) => n.number)).toEqual([1, 1, 2]);
  });
});

describe("cross-references", () => {
  it("offers only the page of a bookmark", () => {
    expect(shows("bookmark").map(([show]) => show)).toEqual(["page"]);
    expect(shows("table")).toHaveLength(3);
  });

  it("finds the innermost captioned table at the caret", () => {
    const table = (from: number, to: number): Target => ({ from, to, kind: "table", name: null, title: "" });
    expect(captionAt([table(0, 100), table(10, 20)], 15)?.from).toBe(10);
    expect(captionAt([table(10, 20)], 30)).toBeUndefined();
  });
});
