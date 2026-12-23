import { describe, expect, it } from "vitest";
import { change, defaultLayout, parseLayout } from "./layout";

describe("panel layout", () => {
  it("survives a round trip", () => {
    const moved = change(defaultLayout, "properties", { dock: "float", x: 40, visible: false });
    expect(parseLayout(JSON.stringify(moved))).toEqual(moved);
  });

  it("falls back when the stored value is damaged", () => {
    expect(parseLayout("{nonsense")).toEqual(defaultLayout);
    const odd = JSON.stringify({ left: 9999, panels: { structure: { dock: "top", width: "wide" } } });
    const parsed = parseLayout(odd);
    expect(parsed.left).toBe(480);
    expect(parsed.panels.structure).toEqual(defaultLayout.panels.structure);
  });
});
