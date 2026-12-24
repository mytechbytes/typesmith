import type { Component, Page, Picture, Placed } from "./api";

/** Points in a centimetre. */
export const CM = 72 / 2.54;

/** Thin things are still given this much to click on, in points. */
const REACH = 6;

const placed = (page: Page): Placed[] => [...page.pictures, ...page.shapes, ...page.marks, ...page.codes];

/**
 * Stands each picture and shape on its page as one character along its lower
 * edge, so that the caret can rest before and after it.
 */
export function withPictures(pages: Page[]): Page[] {
  return pages.map((page) =>
    placed(page).length
      ? {
          ...page,
          glyphs: [
            ...page.glyphs,
            ...placed(page).map((p) => ({ x: p.x, y: p.y + p.height, width: p.width, size: 11, start: p.from, end: p.to })),
          ],
        }
      : page,
  );
}

/** Something can be picked where its character can be edited. */
export const selectable = (page: Page) =>
  placed(page).filter((p) => page.glyphs.some((g) => g.start === p.from && g.end === p.to));

export const pictureAt = (page: Page, x: number, y: number): Placed | undefined =>
  selectable(page).findLast((p) => {
    const dx = Math.max(0, REACH - p.width) / 2;
    const dy = Math.max(0, REACH - p.height) / 2;
    return x >= p.x - dx && x <= p.x + p.width + dx && y >= p.y - dy && y <= p.y + p.height + dy;
  });

/**
 * The size a shape is dragged to, from its laid size in points. Lengths follow
 * the pointer; squares and circles keep their sides equal, lines their angle.
 */
export function reshaped(shape: Component, width: number, height: number, dx: number, dy: number, max: number): Component {
  if (shape.kind === "line") {
    const angle = (parseFloat(shape.angle ?? "0") * Math.PI) / 180;
    const length = Math.hypot(width, height);
    return { ...shape, width: centimetres(dragged(length, dx * Math.cos(angle) + dy * Math.sin(angle), max)) };
  }
  const next = centimetres(dragged(width, dx, max));
  if (shape.kind === "square" || shape.kind === "circle") return { ...shape, width: next };
  return { ...shape, width: next, height: centimetres(dragged(height, dy, max)) };
}

/** The width a corner drag gives, within the page. Lengths are in points. */
export function dragged(width: number, dx: number, max: number): number {
  return Math.min(max, Math.max(CM / 2, width + dx));
}

export const centimetres = (points: number) => `${Math.round((points / CM) * 100) / 100}cm`;

/** Points in each unit the Studio writes. */
const POINTS: Record<string, number> = { cm: CM, mm: CM / 10, in: 72, pt: 1 };

export function splitLength(value: string | null): [string, string] {
  const found = value?.match(/^([\d.]+)(cm|mm|in|pt|%)$/);
  return found ? [found[1], found[2]] : ["", ""];
}

/** A size on the page in `unit`. A share of the width starts at all of it. */
export function inUnit(points: number, unit: string): string {
  if (unit === "%") return "100%";
  return `${Math.round((points / POINTS[unit]) * 100) / 100}${unit}`;
}

/** The picture after a corner drag from `width` by `height` points to `to` wide. */
export function resized(picture: Picture, width: number, height: number, to: number): Picture {
  return {
    ...picture,
    width: centimetres(to),
    height: picture.height === null ? null : centimetres((height * to) / width),
  };
}

const SPECIAL = /[\\#$*_`<>@[\]=+\-/~]/g;

/** Markup that prints exactly `text`. */
export const escapeMarkup = (text: string) => text.replace(SPECIAL, "\\$&");

/** Whether markup is only text, so that it can be edited as text. */
export const isPlain = (markup: string) => !markup.replace(/\\./g, "").match(SPECIAL);

export const plainText = (markup: string) => markup.replace(/\\(.)/g, "$1");
