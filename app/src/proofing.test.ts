import { describe, expect, it } from "vitest";
import { countDetail, countText, parseWords } from "./proofing";

const all = { words: 12, characters: 60, withoutSpaces: 50 };

describe("proofing", () => {
  it("counts the selection within the document", () => {
    expect(countText({ all, selected: null })).toBe("12 words");
    expect(countText({ all, selected: { ...all, words: 3 } })).toBe("3 of 12 words");
    expect(countDetail({ all, selected: null })).toBe("Document: 60 characters, 50 without spaces");
  });

  it("reads the stored dictionary, whatever is in it", () => {
    expect(parseWords('["tiaoma", 4]')).toEqual(["tiaoma"]);
    expect(parseWords("{")).toEqual([]);
    expect(parseWords(null)).toEqual([]);
  });
});
