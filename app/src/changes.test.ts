import { describe, expect, it } from "vitest";
import { describeChange } from "./changes";

describe("changes", () => {
  it("names words, and spacing that has none", () => {
    const of = (deletion: boolean, words: string) =>
      describeChange({ id: 1, deletion, words, from: 0, to: 0, author: "A", date: "2026-01-01" });
    expect(of(false, "new words ")).toBe("Added “new words”");
    expect(of(true, " ")).toBe("Deleted a space or line break");
  });
});
