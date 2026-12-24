import type { Headers, Page, Region } from "./api";

export type Kind = "header" | "footer";

/** Points in a centimetre. */
const CM = 72 / 2.54;

const inside = (region: Region, start: number, end: number) => start >= region.from && end <= region.to;

export const regionAt = (regions: Region[], offset: number) => regions.find((r) => inside(r, offset, offset));

type Sheet = { section: number };

/** The section whose headers a section shows: its own, or the one it follows. */
export function ownerOf(regions: Region[], section: number): number {
  return Math.max(-1, ...regions.map((r) => r.section).filter((s) => s <= section));
}

/** The header or footer a page shows. `page` counts from zero. */
export function shownOn(regions: Region[], kind: Kind, pages: Sheet[], page: number): Region | undefined {
  const section = pages[page]?.section ?? 0;
  const owner = ownerOf(regions, section);
  const named = (name: string) => regions.find((r) => r.section === owner && r.name === name);
  const first = page === 0 || pages[page - 1].section !== section;
  return (
    (first ? named(`${kind}-first`) : undefined) ??
    (page % 2 === 1 ? named(`${kind}-even`) : undefined) ??
    named(kind)
  );
}

function margin(page: Page, set: number | null) {
  return set === null ? (2.5 / 21) * Math.min(page.width, page.height) : set * CM;
}

export function margins(page: Page, headers: Headers) {
  const set = headers.sections[page.section];
  return {
    top: margin(page, set?.top ?? null),
    bottom: margin(page, set?.bottom ?? null),
    left: margin(page, set?.left ?? null),
    right: margin(page, set?.right ?? null),
  };
}

/** Whether a height on the page is in the header's or the footer's space. */
export function marginAt(page: Page, headers: Headers, y: number): Kind | null {
  const space = margins(page, headers);
  if (y < space.top) return "header";
  if (y > page.height - space.bottom) return "footer";
  return null;
}

/** The top and height of the space a header or footer sits in. */
export function band(page: Page, headers: Headers, kind: Kind) {
  const height = margins(page, headers)[kind === "header" ? "top" : "bottom"];
  return { top: kind === "header" ? 0 : page.height - height, height };
}

export const kindOf = (region: Region): Kind => (region.name.startsWith("header") ? "header" : "footer");

/** The page on which a header or footer is edited, preferably `wanted`. */
export function sheetFor(pages: Page[], regions: Region[], region: Region, wanted: number): number {
  const shows = (page: number) => shownOn(regions, kindOf(region), pages, page)?.from === region.from;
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
      const x = margins(page, headers).left;
      const y = space.top + space.height * (kindOf(region) === "header" ? 0.7 : 0.3) + 8;
      glyphs.push({ x, y, width: 0, size: 11, start: region.from, end: region.from });
    }
    return { ...page, glyphs };
  });
}
