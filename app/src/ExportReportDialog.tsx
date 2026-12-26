import { invoke } from "@tauri-apps/api/core";
import { useState, type FormEvent } from "react";

interface Props {
  id: number;
  close: () => void;
}

/** Saves the document and all it needs as one file. */
export function ExportReportDialog({ id, close }: Props) {
  const [secret, setSecret] = useState(false);
  const [data, setData] = useState(true);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const [done, setDone] = useState("");

  const save = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setProblem("");
    setDone("");
    try {
      const path = await invoke<string | null>("export_report", { id, includeSecret: secret, includeData: data });
      if (path) setDone(path);
    } catch (error) {
      setProblem(String(error));
    }
    setBusy(false);
  };

  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && !busy && close()}>
      <form className="dialog publish" role="dialog" aria-label="Export report file" onSubmit={save}>
        <h2>Export report file</h2>
        <p>One file with the document, what it reads, its data settings and its connection. It opens in Studio, and a server takes it as it is.</p>
        <label>
          <input type="checkbox" checked={data} onChange={(e) => setData(e.target.checked)} />
          Include the sample data
        </label>
        <label>
          <input type="checkbox" checked={secret} onChange={(e) => setSecret(e.target.checked)} />
          Include the password or token
        </label>
        {secret && <p className="problem">It is written in the file as it is. Anyone who has the file can read it.</p>}
        {problem && <p role="alert">{problem}</p>}
        {done && <p role="status">Saved {done}</p>}
        <div className="buttons">
          <button type="button" disabled={busy} onClick={close}>
            Close
          </button>
          <button type="submit" autoFocus disabled={busy}>
            {busy ? "Working…" : "Export…"}
          </button>
        </div>
      </form>
    </div>
  );
}
