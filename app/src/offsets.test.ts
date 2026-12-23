import { describe, expect, it } from "vitest";
import { atLine, fromEditor, toEditor } from "./offsets";

describe("offsets", () => {
  // "é" is two bytes, "😀" is four bytes and two UTF-16 units.
  const text = "é\r\n😀 x";

  it("converts in both directions across line endings and wide characters", () => {
    for (const [byte, position] of [[0, 0], [2, 1], [4, 2], [8, 4], [10, 6]]) {
      expect(toEditor(text, byte)).toBe(position);
      expect(fromEditor(text, position)).toBe(byte);
    }
  });

  it("finds a line and column", () => {
    expect(atLine(["ab", "😀cd"], 2, 2)).toBe(5);
  });
});
