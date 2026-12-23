import { describe, expect, it } from "vitest";
import { following } from "./FindBar";

const matches = [
  { from: 2, to: 5 },
  { from: 10, to: 13 },
];

describe("find", () => {
  it("steps through matches and wraps", () => {
    expect(following(matches, { from: 2, to: 5 }, 1)).toEqual(matches[1]);
    expect(following(matches, { from: 10, to: 13 }, 1)).toEqual(matches[0]);
    expect(following(matches, { from: 2, to: 5 }, -1)).toEqual(matches[1]);
    expect(following([], { from: 0, to: 0 }, 1)).toBeUndefined();
  });
});
