import { describe, expect, it } from "vitest";
import { numbered } from "./references";

describe("notes", () => {
  it("numbers footnotes and endnotes apart", () => {
    const note = (from: number, kind: "foot" | "end") => ({ from, to: from + 1, kind, text: "" });
    const found = numbered([note(0, "foot"), note(2, "end"), note(4, "foot")]);
    expect(found.map((n) => n.number)).toEqual([1, 1, 2]);
  });
});
