import type { Page, PlacedPicture } from "./api";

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
