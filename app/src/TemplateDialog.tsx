import { invoke } from "@tauri-apps/api/core";
import { useState, type FormEvent } from "react";
import { FEATURED, searchTemplates, type Template } from "./templates";

interface Props {
  create: (template: string) => Promise<unknown>;
  close: () => void;
}

/** Picks what a new document starts from. */
export function TemplateDialog({ create, close }: Props) {
  const [picked, setPicked] = useState(FEATURED[0].id);
  const [all, setAll] = useState<Template[] | null>(null);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState("");
  const [problem, setProblem] = useState("");
  const found = all ? searchTemplates(all, query) : null;

  const browse = () => {
    setBusy("list");
    setProblem("");
    invoke<Template[]>("template_list")
      .then(setAll)
      .catch((error) => setProblem(String(error)))
      .finally(() => setBusy(""));
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setBusy("create");
    setProblem("");
    create(picked)
      .then(close)
      .catch((error) => {
        setProblem(String(error));
        setBusy("");
      });
  };
  const row = (id: string, title: string, detail: string, about: string) => (
    <button type="button" key={id} className="template" aria-pressed={picked === id} onClick={() => setPicked(id)}>
      <strong>{title}</strong> <span>{detail}</span>
      <small>{about}</small>
    </button>
  );

  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && !busy && close()}>
      <form className="dialog templates" role="dialog" aria-label="New from template" onSubmit={submit}>
        <h2>New from template</h2>
        {FEATURED.map((t) => row(t.id, t.title, t.detail, t.about))}
        <h3>Typst Universe</h3>
        {!found ? (
          <button type="button" onClick={browse} disabled={busy !== ""}>
            {busy === "list" ? "Getting the list…" : "Browse all templates (downloads the list, about 3 MB)"}
          </button>
        ) : (
          <>
            <input
              type="search"
              aria-label="Search templates"
              placeholder={`Search ${all!.length} templates`}
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && e.preventDefault()}
            />
            <div className="found">
              {found.shown.map((t) => row(`@preview/${t.name}:${t.version}`, t.name, `${t.version} · ${t.license}`, t.description))}
              {found.shown.length === 0 && <p className="hint">No template matches every word.</p>}
              {found.more > 0 && <p className="hint">{found.more} more. Type to narrow the list.</p>}
            </div>
          </>
        )}
        <p className="hint">
          Creating makes a new folder. A template not yet on this computer is downloaded from packages.typst.org, with what it needs.
          Each has its own licence.
        </p>
        {problem && <p role="alert">{problem}</p>}
        <div className="buttons">
          <button type="button" onClick={close} disabled={busy === "create"}>
            Cancel
          </button>
          <button type="submit" disabled={busy !== ""}>
            {busy === "create" ? "Creating…" : "Create…"}
          </button>
        </div>
      </form>
    </div>
  );
}
