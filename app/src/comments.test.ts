import { describe, expect, it } from "vitest";
import { authors, bySomeone, nextComment, type Comment } from "./comments";

const comment = (id: number, from: number, author = "Asha", resolved = false): Comment => ({
  id, from, to: from + 1, author, resolved, date: "2026-01-01", text: "x", quote: "x", replies: [],
});

describe("moving between comments", () => {
  const found = [comment(1, 50), comment(2, 10), comment(3, 30, "Ben", true)];

  it("goes by place, skips resolved ones and goes round", () => {
    expect(nextComment(found, null, 0, true)?.id).toBe(2);
    expect(nextComment(found, 2, 0, true)?.id).toBe(1);
    expect(nextComment(found, 1, 0, true)?.id).toBe(2);
    expect(nextComment(found, null, 40, false)?.id).toBe(2);
    expect(nextComment(found, null, 0, false)?.id).toBe(1);
    expect(nextComment([], null, 0, true)).toBeUndefined();
  });

  it("names authors once and matches a thread by any of them", () => {
    const answered = { ...comment(4, 0), replies: [{ author: "Ben", date: "", text: "" }] };
    expect(authors([answered], [{ author: "Cara" }, { author: "" }])).toEqual(["Asha", "Ben", "Cara"]);
    expect(bySomeone(answered, "Ben")).toBe(true);
    expect(bySomeone(answered, "Cara")).toBe(false);
    expect(bySomeone(answered, "")).toBe(true);
  });
});
