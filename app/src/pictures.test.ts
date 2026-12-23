import { describe, expect, it } from "vitest";
import type { Page } from "./api";
import { centimetres, dragged, pictureAt, withPictures } from "./pictures";

const picture = { path: "a.png", width: null, alt: null, caption: null, align: null, inline: false };
const page: Page = {
  width: 595,
  height: 842,
  hash: "",
  svg: null,
  glyphs: [],
  section: 0,
  pictures: [{ x: 70, y: 80, width: 100, height: 50, from: 4, to: 20, picture }],
};

describe("pictures", () => {
  it("is one character on the page, picked by its area", () => {
    const [laid] = withPictures([page]);
    expect(laid.glyphs).toMatchObject([{ start: 4, end: 20, y: 130 }]);
    expect(pictureAt(laid, 100, 100)?.from).toBe(4);
    expect(pictureAt(laid, 300, 100)).toBeUndefined();
    // Not while its text cannot be edited.
    expect(pictureAt(page, 100, 100)).toBeUndefined();
  });

  it("resizes within the page and writes centimetres", () => {
    expect(dragged(100, 1000, 450)).toBe(450);
    expect(dragged(100, -1000, 450)).toBeCloseTo(14.17, 1);
    expect(centimetres(85.04)).toBe("3cm");
  });
});
