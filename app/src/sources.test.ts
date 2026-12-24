import { describe, expect, it } from "vitest";
import { describeSource, formFields } from "./sources";

describe("sources", () => {
  it("describes a source by its authors, year and title", () => {
    const of = (author: string) => describeSource({ key: "k", fields: { author, year: "2024", title: "Study" } });
    expect(of("Rao, Asha")).toBe("Rao (2024). Study");
    expect(of("Rao, Asha; Sen, B; Das, C")).toBe("Rao et al. (2024). Study");
    expect(describeSource({ key: "k", fields: {} })).toBe("k");
  });

  it("shows what a record holds even when its type does not usually", () => {
    const names = formFields("web", { publisher: "P" }).map(([name]) => name);
    expect(names).toEqual(["title", "author", "year", "url", "publisher"]);
  });
});
