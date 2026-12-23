import type { Page, Picture, PlacedPicture } from "./api";

/** Points in a centimetre. */
export const CM = 72 / 2.54;

/**
 * Stands each picture on its page as one character along its lower edge, so
 * that the caret can rest before and after it.
 */
export function withPictures(pages: Page[]): Page[] {
  return pages.map((page) =>
    page.pictures.length
      ? {
          ...page,
          glyphs: [
            ...page.glyphs,
            ...page.pictures.map((p) => ({ x: p.x, y: p.y + p.height, width: p.width, size: 11, start: p.from, end: p.to })),
          ],
        }
      : page,
  );
}

/** A picture can be picked where its character can be edited. */
export const selectable = (page: Page) =>
  page.pictures.filter((p) => page.glyphs.some((g) => g.start === p.from && g.end === p.to));

export const pictureAt = (page: Page, x: number, y: number): PlacedPicture | undefined =>
  selectable(page).findLast((p) => x >= p.x && x <= p.x + p.width && y >= p.y && y <= p.y + p.height);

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
