import { Braces, BookMarked, Code, ListChecks, MessagesSquare, PanelLeft, Settings2, SpellCheck, TableOfContents, TriangleAlert, type LucideIcon } from "lucide-react";
import { titles, type Layout, type PanelId } from "./layout";

const windows: [PanelId, string, LucideIcon][] = [
  ["structure", "Structure", TableOfContents],
  ["diagnostics", "Problems", TriangleAlert],
  ["properties", "Properties", Settings2],
  ["data", "Data", Braces],
  ["code", "Code", Code],
  ["references", "References", PanelLeft],
  ["sources", "Sources", BookMarked],
  ["comments", "Comments", MessagesSquare],
  ["changes", "Changes", ListChecks],
  ["proof", "Check", SpellCheck],
];

/** The windows down the left edge. Pressing one opens it, or closes it if it is open. */
export function WindowRail({ layout, toggle }: { layout: Layout; toggle: (id: PanelId) => void }) {
  return (
    <nav className="rail" aria-label="Windows">
      {windows.map(([id, label, Icon]) => (
        <button key={id} title={titles[id]} aria-pressed={layout.panels[id].visible} onClick={() => toggle(id)}>
          <Icon size={15} />
          <span>{label}</span>
        </button>
      ))}
    </nav>
  );
}
