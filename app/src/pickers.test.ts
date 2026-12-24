import { describe, expect, it } from "vitest";
import { matching } from "./Pickers";

const all = [
  { name: "arrow.r.long", value: "⟶" },
  { name: "arrow.l", value: "←" },
  { name: "heart", value: "♥" },
];

describe("symbol search", () => {
  it("matches every word of a name, or the character itself", () => {
    expect(matching(all, "long arrow").map((s) => s.value)).toEqual(["⟶"]);
    expect(matching(all, "arrow.l").map((s) => s.value)).toEqual(["⟶", "←"]);
    expect(matching(all, "♥")).toHaveLength(1);
    expect(matching(all, "")).toHaveLength(3);
  });
});
