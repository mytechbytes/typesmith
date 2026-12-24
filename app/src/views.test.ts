import { describe, expect, it } from "vitest";
import { fitPage } from "./views";

describe("fit page", () => {
  const page = { width: 100, height: 200 };

  it("takes the tighter of width and height, within the zoom limits", () => {
    expect(fitPage({ width: 1048, height: 448 }, page, 1)).toBe(200);
    expect(fitPage({ width: 148, height: 4048 }, page, 1)).toBe(100);
    expect(fitPage({ width: 49, height: 49 }, page, 1)).toBe(25);
    expect(fitPage({ width: 9000, height: 9000 }, page, 1)).toBe(400);
  });
});
