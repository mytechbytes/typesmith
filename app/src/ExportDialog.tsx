import { useState, type FormEvent } from "react";

export type ExportFormat = "pdf" | "pdfA2b" | "pdfA3b" | "png" | "jpeg" | "svg";

export interface ExportChoice {
  format: ExportFormat;
  pages: string;
  dpi: number;
  /** Page pictures go into one ZIP and not into files of their own. */
  zip: boolean;
}

interface Props {
  choose: (choice: ExportChoice) => void;
  close: () => void;
}

export function ExportDialog({ choose, close }: Props) {
  const [choice, setChoice] = useState<ExportChoice>({ format: "pdf", pages: "", dpi: 150, zip: false });
  const pictures = choice.format === "png" || choice.format === "jpeg" || choice.format === "svg";
  const submit = (event: FormEvent) => {
    event.preventDefault();
    choose({ ...choice, zip: pictures && choice.zip });
    close();
  };
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog" role="dialog" aria-label="Export" onSubmit={submit}>
        <h2>Export</h2>
        <label>
          Format
          <select autoFocus value={choice.format} onChange={(e) => setChoice({ ...choice, format: e.target.value as ExportFormat })}>
            <option value="pdf">PDF</option>
            <option value="pdfA2b">PDF/A-2b (archive)</option>
            <option value="pdfA3b">PDF/A-3b (archive)</option>
            <option value="png">PNG pictures</option>
            <option value="jpeg">JPEG pictures</option>
            <option value="svg">SVG pictures</option>
          </select>
        </label>
        <label>
          Pages
          <input placeholder="All, or 1-3, 5" value={choice.pages} onChange={(e) => setChoice({ ...choice, pages: e.target.value })} />
        </label>
        {(choice.format === "png" || choice.format === "jpeg") && (
          <label>
            Resolution
            <select value={choice.dpi} onChange={(e) => setChoice({ ...choice, dpi: Number(e.target.value) })}>
              <option value={72}>72 dpi (screen)</option>
              <option value={150}>150 dpi</option>
              <option value={300}>300 dpi (print)</option>
            </select>
          </label>
        )}
        {pictures && (
          <label>
            <input type="checkbox" checked={choice.zip} onChange={(e) => setChoice({ ...choice, zip: e.target.checked })} />
            Put the pages in one ZIP file
          </label>
        )}
        <div className="buttons">
          <button type="button" onClick={close}>
            Cancel
          </button>
          <button type="submit">Export…</button>
        </div>
      </form>
    </div>
  );
}
