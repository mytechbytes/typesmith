import { describe, expect, it } from "vitest";
import { commands, ribbon } from "./commands";
import { entries, search } from "./search";

const shown = (query: string) => search(query).map((e) => e.path.join(" → "));

describe("searching the tools", () => {
  it("shows where an item lives", () => {
    expect(shown("Read Aloud")[0]).toBe("Review → Read Aloud");
    expect(shown("heading 2")[0]).toBe("Format → Style → Heading 2");
    expect(shown("bold")[0]).toBe("Home → Font → Bold");
    expect(shown("merge")[0]).toBe("Table → Merge Cells");
  });

  it("finds by words in any order, and by what a button does", () => {
    expect(shown("aloud review")).toContain("Review → Read Aloud");
    expect(shown("spelling")).toContain("Review → Check Document");
  });

  it("gives at most ten, and nothing for nothing", () => {
    expect(search("e")).toHaveLength(10);
    expect(search("  ")).toEqual([]);
    expect(search("zzzz")).toEqual([]);
  });

  it("lists every ribbon button once", () => {
    const listed = entries.flatMap((e) => ("command" in e.run ? [e.run.command] : []));
    expect(new Set(listed).size).toBe(listed.length);
    for (const id of Object.values(ribbon).flatMap((groups) => groups.flatMap((g) => g.items))) {
      expect(listed, id).toContain(id);
      expect(commands[id], id).toBeDefined();
    }
  });
});
