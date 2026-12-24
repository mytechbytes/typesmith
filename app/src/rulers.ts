/** Rulers, guides and the grid. Places are in Typst points from a page's top left. */
export const CM = 72 / 2.54;

export type Axis = "x" | "y";

/** `x` are upright guides, by their distance across; `y` level ones, by their distance down. */
export type Guides = Record<Axis, number[]>;

export const NO_GUIDES: Guides = { x: [], y: [] };

export const GRID_STEPS = [0.25, 0.5, 1];

/**
 * The nearest guide or grid line within `reach` of a place, or else the place
 * itself. `grid` is the spacing in points, or null when there is no grid.
 */
export function snap(value: number, guides: number[], grid: number | null, reach: number): number {
  const lines = grid ? [...guides, Math.round(value / grid) * grid] : guides;
  const near = lines.reduce((best, line) => (Math.abs(line - value) < Math.abs(best - value) ? line : best), Infinity);
  return Math.abs(near - value) <= reach ? near : value;
}

/** Guides by file, as stored. Anything unreadable is left out. */
export function parseGuides(stored: string | null): Record<string, Guides> {
  try {
    const found: unknown = JSON.parse(stored ?? "{}");
    const numbers = (value: unknown) => (Array.isArray(value) ? value.filter((n): n is number => typeof n === "number") : []);
    return Object.fromEntries(
      Object.entries((found ?? {}) as Record<string, Partial<Guides>>).map(([file, guides]) => [
        file,
        { x: numbers(guides?.x), y: numbers(guides?.y) },
      ]),
    );
  } catch {
    return {};
  }
}

/** A distance in points as the centimetres the engine takes, never negative. */
export const inCm = (points: number) => Math.max(0, Math.round((points / CM) * 100) / 100);

export interface Margins {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

export interface Indents {
  left: number;
  right: number;
  first: number;
}

export type Marker = "marginLeft" | "marginRight" | "marginTop" | "marginBottom" | "left" | "right" | "first";

/** Where a marker sits along its ruler. */
export function markerAt(marker: Marker, size: { width: number; height: number }, margins: Margins, indents: Indents): number {
  switch (marker) {
    case "marginLeft":
      return margins.left;
    case "marginRight":
      return size.width - margins.right;
    case "marginTop":
      return margins.top;
    case "marginBottom":
      return size.height - margins.bottom;
    case "left":
      return margins.left + indents.left;
    case "first":
      return margins.left + indents.left + indents.first;
    case "right":
      return size.width - margins.right - indents.right;
  }
}

/** What a marker let go at `at` sets, in centimetres. */
export function markerSets(marker: Marker, at: number, size: { width: number; height: number }, margins: Margins, indents: Indents): number {
  switch (marker) {
    case "marginLeft":
    case "marginTop":
      return inCm(at);
    case "marginRight":
      return inCm(size.width - at);
    case "marginBottom":
      return inCm(size.height - at);
    case "left":
      return inCm(at - margins.left);
    case "first":
      return inCm(at - margins.left - indents.left);
    case "right":
      return inCm(size.width - margins.right - at);
  }
}
