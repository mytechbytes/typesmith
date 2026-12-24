/** How the pages are shown. */
export type Presentation = "reading" | "preview";

/** The zoom at which a whole page shows in an area, allowing for its padding. */
export function fitPage(area: { width: number; height: number }, page: { width: number; height: number }, scale: number): number {
  const fit = Math.min((area.width - 48) / (page.width * scale), (area.height - 48) / (page.height * scale));
  return Math.min(400, Math.max(25, Math.floor(fit * 100)));
}
