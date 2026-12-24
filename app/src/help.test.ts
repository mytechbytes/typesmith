import { describe, expect, it } from "vitest";
import { shortcuts } from "./help";

describe("the guide's shortcuts", () => {
  it("lists those of the buttons and the menu, once each", () => {
    const names = shortcuts().map(([name]) => name);
    expect(names).toContain("Export");
    expect(names).toContain("Print");
    expect(names).toContain("Search Tools");
    expect(new Set(shortcuts().map(([, keys]) => keys)).size).toBe(names.length);
  });
});
