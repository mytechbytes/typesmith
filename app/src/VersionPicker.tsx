import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";

interface Props {
  name: string;
  version: string;
  pick: (version: string) => void;
  disabled?: boolean;
}

/** Chooses another version of a public package, from the list on Typst Universe. */
export function VersionPicker({ name, version, pick, disabled }: Props) {
  const [versions, setVersions] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const load = () => {
    setBusy(true);
    setProblem("");
    invoke<string[]>("package_versions", { name })
      .then(setVersions)
      .catch((error) => setProblem(String(error)))
      .finally(() => setBusy(false));
  };

  if (!versions) {
    return (
      <>
        <button type="button" onClick={load} disabled={disabled || busy} title="Downloads the package list, about 3 MB">
          {busy ? "Getting the list…" : "Other versions…"}
        </button>
        {problem && <p role="alert">{problem}</p>}
      </>
    );
  }
  return (
    <label>
      Version of {name}
      <select value={version} disabled={disabled} onChange={(e) => pick(e.target.value)}>
        {!versions.includes(version) && <option value={version}>{version}</option>}
        {versions.map((v) => (
          <option key={v} value={v}>
            {v}
          </option>
        ))}
      </select>
    </label>
  );
}
