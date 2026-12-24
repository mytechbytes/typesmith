import { describe, expect, it } from "vitest";
import { CM, markerAt, markerSets, parseGuides, snap, type Marker } from "./rulers";

describe("snapping", () => {
  it("takes the nearest line within reach", () => {
    expect(snap(103, [100, 108], null, 5)).toBe(100);
    expect(snap(103, [], 10, 5)).toBe(100);
    expect(snap(103, [104], 10, 5)).toBe(104);
    expect(snap(103, [], null, 5)).toBe(103);
    expect(snap(106, [100], null, 5)).toBe(106);
  });
});

describe("ruler markers", () => {
  const size = { width: 21 * CM, height: 29.7 * CM };
  const margins = { left: 2 * CM, right: 2 * CM, top: CM, bottom: CM };
  const indents = { left: CM, right: CM, first: CM };

  it("sets what it shows", () => {
    const shown: Record<Marker, number> = {
      marginLeft: 2, marginRight: 2, marginTop: 1, marginBottom: 1, left: 1, right: 1, first: 1,
    };
    for (const [marker, value] of Object.entries(shown) as [Marker, number][]) {
      expect(markerSets(marker, markerAt(marker, size, margins, indents), size, margins, indents), marker).toBe(value);
    }
    expect(markerSets("left", 0, size, margins, indents)).toBe(0);
  });

  it("reads stored guides, whatever is there", () => {
    expect(parseGuides('{"a.typ":{"x":[1,"2"]}}')).toEqual({ "a.typ": { x: [1], y: [] } });
    expect(parseGuides("nonsense")).toEqual({});
  });
});
