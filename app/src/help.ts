/** The built-in guide: what to know first, and the keyboard shortcuts. */
import { commands } from "./commands";

export const GUIDE: { title: string; points: string[] }[] = [
  {
    title: "Writing",
    points: [
      "Design view edits on the page; Source view shows the Typst text. Both change the same file.",
      "Select text and use the Home tab for fonts, paragraphs and styles.",
      "The Insert tab adds tables, pictures, shapes, codes and more.",
      "Search tools, at the end of the tab row, finds any button or menu item.",
    ],
  },
  {
    title: "Reports and data",
    points: [
      "Start from File, From template.",
      "The Data panel holds sample values and the fields you can place in the page.",
    ],
  },
  {
    title: "Review",
    points: [
      "Comment on a selection, or turn on Track Changes before editing.",
      "Comments and changes are never printed. Clean Copy saves a file without them.",
      "Check Document looks for spelling, grammar and accessibility problems.",
    ],
  },
  {
    title: "Output",
    points: [
      "File, Export writes PDF, PDF/A, PNG, JPEG or SVG, for all pages or some.",
      "Print opens a PDF in your system's viewer; print it from there.",
    ],
  },
];

/** Shortcuts that belong to no button. */
const MORE: [string, string][] = [
  ["Search Tools", "Mod+Shift+P"],
  ["Select All", "Mod+A"],
  ["Bold", "Mod+B"],
  ["Italic", "Mod+I"],
  ["Underline", "Mod+U"],
  ["Clear Formatting", "Mod+\\"],
];

export function shortcuts(): [string, string][] {
  const listed = Object.values(commands).flatMap((c): [string, string][] => (c.keys && !c.later ? [[c.label, c.keys]] : []));
  return [...listed, ...MORE];
}
