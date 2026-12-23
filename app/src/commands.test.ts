import { describe, expect, it } from "vitest";
import { commands, ribbon } from "./commands";

describe("ribbon", () => {
  it("only refers to commands that exist", () => {
    const missing = Object.values(ribbon).flatMap((groups) => groups.flatMap((g) => g.items.filter((i) => !commands[i])));
    expect(missing).toEqual([]);
  });
});
