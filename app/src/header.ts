import type { Headers, Page, Region } from "./api";

export type Kind = "header" | "footer";

/** Points in a centimetre. */
const CM = 72 / 2.54;

const inside = (region: Region, start: number, end: number) => start >= region.from && end <= region.to;

export const regionAt = (regions: Region[], offset: number) => regions.find((r) => inside(r, offset, offset));

/** The header or footer a page shows. `page` counts from zero. */
export function shownOn(regions: Region[], kind: Kind, page: number): Region | undefined {
  const named = (name: string) => regions.find((r) => r.name === name);
  return (
    (page === 0 ? named(`${kind}-first`) : undefined) ??
    (page % 2 === 1 ? named(`${kind}-even`) : undefined) ??
    named(kind)
  );
}

function margin(page: Page, set: number | null) {
  return set === null ? (2.5 / 21) * Math.min(page.width, page.height) : set * CM;
}

/** Whether a height on the page is in the header's or the footer's space. */
export function marginAt(page: Page, headers: Headers, y: number): Kind | null {
  if (y < margin(page, headers.top)) return "header";
  if (y > page.height - margin(page, headers.bottom)) return "footer";
  return null;
}

/** The top and height of the space a header or footer sits in. */
export function band(page: Page, headers: Headers, kind: Kind) {
  const height = margin(page, kind === "header" ? headers.top : headers.bottom);
  return { top: kind === "header" ? 0 : page.height - height, height };
}

export const kindOf = (region: Region): Kind => (region.name.startsWith("header") ? "header" : "footer");

/** The page on which a header or footer is edited, preferably `wanted`. */
export function sheetFor(pages: Page[], regions: Region[], region: Region, wanted: number): number {
  const shows = (page: number) => shownOn(regions, kindOf(region), page)?.name === region.name;
  if (wanted < pages.length && shows(wanted)) return wanted;
  return Math.max(0, pages.findIndex((_, i) => shows(i)));
}

/**
 * The pages with only the text that can be edited now: the body, or one header
 * or footer on one page, since it repeats on the others.
 */
export function editable(pages: Page[], headers: Headers, region: Region | undefined, sheet: number): Page[] {
  if (!headers.regions.length) return pages;
  return pages.map((page, index) => {
    if (!region) {
      const body = page.glyphs.filter((g) => !headers.regions.some((r) => inside(r, g.start, g.end)));
      return { ...page, glyphs: body };
    }
    const glyphs = index === sheet ? page.glyphs.filter((g) => inside(region, g.start, g.end)) : [];
    if (index === sheet && !glyphs.length) {
      // Stands for the empty content, so that the caret has a place.
      const space = band(page, headers, kindOf(region));
      const x = margin(page, headers.left);
      const y = space.top + space.height * (kindOf(region) === "header" ? 0.7 : 0.3) + 8;
      glyphs.push({ x, y, width: 0, size: 11, start: region.from, end: region.from });
    }
    return { ...page, glyphs };
  });
}
