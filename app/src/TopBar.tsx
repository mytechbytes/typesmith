import { FileDown, Package, Send } from "lucide-react";
import { type ReactNode } from "react";

interface Props {
  search: ReactNode;
  view: string;
  hasDocument: boolean;
  run: (command: string) => void;
}

/** The name, the tool search and the actions reached for most. */
export function TopBar({ search, view, hasDocument, run }: Props) {
  return (
    <header className="top-bar">
      <span className="brand">
        <span aria-hidden="true">T</span>
        TypeSmith
      </span>
      {search}
      <div className="views" role="group" aria-label="View">
        <button aria-pressed={view === "design"} onClick={() => run("design")}>
          Design
        </button>
        <button aria-pressed={view === "source"} onClick={() => run("source")}>
          Source
        </button>
      </div>
      <button className="action" title="Export as a .tsreport file" disabled={!hasDocument} onClick={() => run("exportReport")}>
        <Package size={13} />
        <span>Report file</span>
      </button>
      <button className="action" title="Export as PDF or pictures" disabled={!hasDocument} onClick={() => run("exportPdf")}>
        <FileDown size={13} />
        <span>Export PDF</span>
      </button>
      <button className="action primary" title="Publish to TypeSmith Server" disabled={!hasDocument} onClick={() => run("publish")}>
        <Send size={13} />
        <span>Publish</span>
      </button>
    </header>
  );
}
