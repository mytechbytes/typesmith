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

describe("one window on each side", () => {
  const shown = (layout: typeof defaultLayout) =>
    Object.entries(layout.panels).flatMap(([id, p]) => (p.visible ? [`${id}:${p.dock}`] : []));

  it("replaces what was on that side", () => {
    expect(shown(change(defaultLayout, "data", { visible: true }))).toEqual(["properties:right", "data:left"]);
    expect(shown(change(defaultLayout, "structure", { dock: "right" }))).toEqual(["structure:right"]);
  });

  it("leaves floating windows out of it", () => {
    const floated = change(defaultLayout, "data", { visible: true, dock: "float" });
    expect(shown(floated)).toEqual(["structure:left", "properties:right", "data:float"]);
  });

  it("thins out a layout stored with several on a side", () => {
    const stored = JSON.stringify({ panels: { data: { visible: true, dock: "left" }, code: { visible: true, dock: "left" } } });
    expect(shown(parseLayout(stored))).toEqual(["structure:left", "properties:right"]);
  });
});
