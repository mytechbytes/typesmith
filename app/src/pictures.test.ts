import { describe, expect, it } from "vitest";
import type { Page } from "./api";
import {
  centimetres, dragged, escapeMarkup, inUnit, isPlain, pictureAt, plainText, reshaped, resized, splitLength, withPictures,
} from "./pictures";

const picture = {
  height: null, border: null, borderColor: null, borderStyle: null, radius: null, fill: null, padding: null,
  above: null, below: null, path: "a.png", width: null, alt: null, caption: null, label: null, align: null, inline: false,
};
const page: Page = {
  width: 595,
  height: 842,
  hash: "",
  svg: null,
  glyphs: [],
  section: 0,
  shapes: [],
  marks: [], codes: [],
  cells: [],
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

describe("picture settings", () => {
  it("splits and converts lengths", () => {
    expect(splitLength("2.5cm")).toEqual(["2.5", "cm"]);
    expect(splitLength(null)).toEqual(["", ""]);
    expect(inUnit(72, "in")).toBe("1in");
    expect(inUnit(72, "mm")).toBe("25.4mm");
    expect(inUnit(72, "%")).toBe("100%");
  });

  it("keeps the proportions when both sizes are set", () => {
    const sized = { ...picture, width: "4cm", height: "2cm" };
    expect(resized(sized, 100, 50, 200)).toMatchObject({ width: "7.06cm", height: "3.53cm" });
    expect(resized(picture, 100, 50, 200).height).toBeNull();
  });

  it("writes a plain caption as text, not as code", () => {
    const typed = "Plan #1 [a/b] *x*";
    expect(isPlain(escapeMarkup(typed))).toBe(true);
    expect(plainText(escapeMarkup(typed))).toBe(typed);
    expect(isPlain("A *bold* one")).toBe(false);
  });
});

describe("shapes", () => {
  const shape = {
    kind: "rectangle" as const, width: "4cm", height: "2cm", inset: null, stroke: "1pt", strokeColor: null,
    strokeStyle: null, radius: null, fill: null, above: null, below: null, gutter: null, angle: null,
    align: null, inline: false, widths: [],
  };

  it("resizes each side on its own, but not for a square", () => {
    expect(reshaped(shape, 100, 50, 10, -100, 450)).toMatchObject({ width: "3.88cm", height: "0.5cm" });
    expect(reshaped({ ...shape, kind: "square" }, 100, 100, 10, 90, 450)).toMatchObject({ width: "3.88cm", height: "2cm" });
  });

  it("lengthens a line along its direction", () => {
    expect(reshaped({ ...shape, kind: "line", angle: "90deg" }, 0, 100, 0, 10, 450).width).toBe("3.88cm");
  });
});
