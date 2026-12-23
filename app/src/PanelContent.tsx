import { useEffect, useState } from "react";
import type { Diagnostic, OpenDocument, Properties } from "./api";

export function Structure({ document, go }: { document: OpenDocument | null; go: (offset: number) => void }) {
  if (!document?.outline.length) return <p className="empty">Headings appear here.</p>;
  return (
    <ul className="outline">
      {document.outline.map((heading) => (
        <li key={heading.offset}>
          <button style={{ paddingLeft: 8 + (heading.level - 1) * 12 }} onClick={() => go(heading.offset)}>
            {heading.title || "(empty heading)"}
          </button>
        </li>
      ))}
    </ul>
  );
}

export function Diagnostics({ found, go }: { found: Diagnostic[]; go: (diagnostic: Diagnostic) => void }) {
  if (!found.length) return <p className="empty">No problems.</p>;
  return (
    <ul className="problems">
      {found.map((d, i) => (
        <li key={i}>
          <button onClick={() => go(d)}>
            <strong>{d.error ? "Error" : "Warning"}</strong>
            {` ${d.file ?? "This document"}`}
            {d.line !== null && `, line ${d.line}, column ${d.column}`}
            {d.context && `, in ${d.context}`}
            <br />
            {d.message}
            {d.hints.map((hint) => (
              <em key={hint}>
                <br />
                Suggestion: {hint}
              </em>
            ))}
          </button>
        </li>
      ))}
    </ul>
  );
}

export function PropertyForm({ document, apply }: { document: OpenDocument | null; apply: (p: Properties) => void }) {
  const [draft, setDraft] = useState<Properties>({ title: "", author: "" });
  const title = document?.properties.title ?? null;
  const author = document?.properties.author ?? null;
  useEffect(() => setDraft({ title, author }), [document?.id, title, author]);
  if (!document) return <p className="empty">No document is open.</p>;
  const field = (key: keyof Properties, label: string) => (
    <label>
      {label}
      <input
        value={draft[key] ?? ""}
        disabled={document.properties[key] === null}
        placeholder={document.properties[key] === null ? "Set by code" : ""}
        onChange={(e) => setDraft({ ...draft, [key]: e.target.value })}
      />
    </label>
  );
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        apply(draft);
      }}
    >
      {field("title", "Title")}
      {field("author", "Author")}
      <button type="submit">Apply</button>
    </form>
  );
}
