import { Download } from "lucide-react";

interface Props {
  missing: string[];
  busy: boolean;
  download: () => void;
}

/** Says which packages a document needs, and fetches them when asked. */
export function PackageBar({ missing, busy, download }: Props) {
  return (
    <div className="package-bar" role="status">
      <span>
        Not on this computer: <strong>{missing.join(", ")}</strong>. Downloading gets {missing.length === 1 ? "it" : "them"}, and
        anything {missing.length === 1 ? "it needs" : "they need"}, from packages.typst.org. Each package has its own licence.
      </span>
      <button onClick={download} disabled={busy}>
        <Download size={13} /> {busy ? "Downloading…" : "Download"}
      </button>
    </div>
  );
}
