import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { KINDS, type Saved, isDatabase } from "./connections";
import {
  EMPTY,
  entry,
  fitted,
  unnamed,
  type Definition,
  type EntryDefinition,
  type ParamDefinition,
  type ParamKind,
  type ReportInfo,
} from "./datasets";

interface Props {
  document: number;
  /** Changes when the document or the saved connections do. */
  version: string;
  /** The document's data changed. */
  filled: () => void;
  manage: () => void;
}

/** Names and queries are typed exactly, with no help from the system. */
const exact = { autoCapitalize: "off", autoCorrect: "off", spellCheck: false };

/** More than this is not worth showing. */
const SHOWN = 20_000;

/** The connection a document reads, and what it reads from it. */
export function ConnectionData({ document, version, filled, manage }: Props) {
  const [list, setList] = useState<Saved[]>([]);
  const [info, setInfo] = useState<ReportInfo | null>(null);
  const [draft, setDraft] = useState<Definition>(EMPTY);
  const [values, setValues] = useState<Record<string, string>>({});
  const [secret, setSecret] = useState("");
  const [preview, setPreview] = useState("");
  const [message, setMessage] = useState("");
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const [times, setTimes] = useState(0);

  useEffect(() => {
    let stale = false;
    setPreview("");
    setMessage("");
    setProblem("");
    setSecret("");
    void Promise.all([invoke<Saved[]>("connection_list"), invoke<ReportInfo>("report_info", { id: document })])
      .then(([saved, found]) => {
        if (stale) return;
        setList(saved);
        setInfo(found);
        setDraft(found.definition ?? EMPTY);
      })
      .catch((error) => !stale && setProblem(String(error)));
    return () => {
      stale = true;
    };
  }, [document, version, times]);

  const chosen = list.find((s) => s.connection.name === draft.connection)?.connection;
  const database = isDatabase(chosen?.type);
  const pipeline = chosen?.type === "mongodb";
  const changed = JSON.stringify(draft) !== JSON.stringify(info?.definition ?? EMPTY);
  const missing = unnamed(draft);
  const ready = chosen !== undefined && draft.entries.length > 0 && !busy;

  const ask = async (work: () => Promise<void>) => {
    setBusy(true);
    setProblem("");
    setMessage("");
    try {
      await work();
    } catch (error) {
      setProblem(String(error));
    }
    setBusy(false);
  };

  const save = () =>
    ask(async () => {
      const next = fitted(draft, chosen?.type);
      if (await invoke<boolean>("report_save", { id: document, definition: next })) {
        setInfo((old) => ({ problem: null, carried: null, from_file: false, ...old, definition: next }));
        setDraft(next);
        setMessage("Saved.");
      }
    });

  const run = (fill: boolean) =>
    ask(async () => {
      setPreview("");
      const definition = fitted(draft, chosen?.type);
      const found = await invoke<string | null>("report_data", { id: document, definition, values, fill });
      if (found === null) return;
      if (!fill) return setPreview(found.length > SHOWN ? `${found.slice(0, SHOWN)}\n…` : found);
      setInfo((old) => old && { ...old, definition });
      setDraft(definition);
      setMessage("The document's data was refreshed.");
      filled();
    });

  const batched = (patch: Partial<EntryDefinition>) => setDraft({ ...draft, batch: { ...draft.batch!, ...patch } });
  const batching = (on: boolean) => {
    const { batch: _, ...without } = draft;
    // What was there is kept, should it be ticked again before saving.
    setDraft(on ? { ...without, batch: info?.definition?.batch ?? entry() } : without);
  };
  const add = () =>
    ask(async () => {
      await invoke("report_add_connection", { id: document, name: info!.carried!.name, secret: secret || null });
      setTimes((n) => n + 1);
    });

  const param = (at: number, patch: Partial<ParamDefinition>) =>
    setDraft({ ...draft, params: draft.params.map((p, i) => (i === at ? { ...p, ...patch } : p)) });
  const change = (at: number, patch: Partial<EntryDefinition>) =>
    setDraft({ ...draft, entries: draft.entries.map((e, i) => (i === at ? { ...e, ...patch } : e)) });

  return (
    <section className="connection-data">
      <label>
        Connection
        <select value={draft.connection} onChange={(e) => setDraft({ ...draft, connection: e.target.value })}>
          <option value="">None: sample data only</option>
          {draft.connection && !chosen && <option value={draft.connection}>{draft.connection} (not set up here)</option>}
          {list.map(({ connection }) => (
            <option key={connection.name} value={connection.name}>
              {connection.name} — {KINDS.find((k) => k.kind === connection.type)?.label}
            </option>
          ))}
        </select>
      </label>
      <button type="button" onClick={manage}>
        Manage connections…
      </button>
      {info?.problem && <p role="alert">{info.problem}</p>}
      {info?.carried && info.carried.name === draft.connection && !chosen && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void add();
          }}
        >
          <p className="empty">The report file brings the connection {info.carried.name}.</p>
          {info.carried.ask && (
            <label>
              {info.carried.kind === "rest" ? "Password or token" : "Password"}
              <input type="password" autoComplete="off" value={secret} onChange={(e) => setSecret(e.target.value)} />
            </label>
          )}
          <button type="submit" disabled={busy}>
            Add {info.carried.name} to this computer
          </button>
        </form>
      )}

      {draft.connection && (
        <>
          <strong>Query parameters</strong>
          {draft.params.map((p, i) => (
            <div className="parameter" key={i}>
              <input {...exact} aria-label="Parameter name" placeholder="name" value={p.name} onChange={(e) => param(i, { name: e.target.value })} />
              <select aria-label="Parameter type" value={p.type} onChange={(e) => param(i, { type: e.target.value as ParamKind })}>
                <option value="text">Text</option>
                <option value="number">Number</option>
                <option value="boolean">Yes/No</option>
                <option value="date">Date</option>
              </select>
              <label className="check">
                <input type="checkbox" checked={p.required} onChange={(e) => param(i, { required: e.target.checked })} />
                Required
              </label>
              <input {...exact} aria-label={`Default of ${p.name}`} placeholder="default" value={p.default} onChange={(e) => param(i, { default: e.target.value })} />
              <input
                {...exact}
                aria-label={`Value of ${p.name} for preview`}
                placeholder="value to preview"
                value={values[p.name] ?? ""}
                onChange={(e) => setValues({ ...values, [p.name]: e.target.value })}
              />
              <button type="button" aria-label="Remove parameter" onClick={() => setDraft({ ...draft, params: draft.params.filter((_, at) => at !== i) })}>
                ×
              </button>
            </div>
          ))}
          <button
            type="button"
            onClick={() => {
              const names = missing.length ? missing : [""];
              const added = names.map((name): ParamDefinition => ({ name, type: "text", required: true, default: "" }));
              setDraft({ ...draft, params: [...draft.params, ...added] });
            }}
          >
            {missing.length ? `Add ${missing.join(", ")}` : "Add parameter"}
          </button>

          <strong>Data</strong>
          {draft.entries.map((e, i) => (
            <div className="entry" key={i}>
              <div className="row">
                <input {...exact} aria-label="Data name" placeholder={i ? "items" : "invoice"} value={e.name} onChange={(event) => change(i, { name: event.target.value })} />
                <select aria-label="Rows" value={e.rows} onChange={(event) => change(i, { rows: event.target.value as "one" | "many" })}>
                  <option value="one">One row</option>
                  <option value="many">Many rows</option>
                </select>
                <button type="button" aria-label={`Remove ${e.name || "data"}`} onClick={() => setDraft({ ...draft, entries: draft.entries.filter((_, at) => at !== i) })}>
                  ×
                </button>
              </div>
              {(database || (!chosen && e.sql)) && (
                <textarea
                  {...exact}
                  aria-label={`Query of ${e.name}`}
                  rows={3}
                  placeholder={
                    pipeline
                      ? `{"collection": "${i ? "invoice_items" : "invoices"}", "pipeline": [{"$match": {"${i ? "invoice_no" : "no"}": :invoice_no}}]}`
                      : i
                        ? "select * from invoice_items where invoice_no = :invoice_no"
                        : "select * from invoices where no = :invoice_no"
                  }
                  value={e.sql}
                  onChange={(event) => change(i, { sql: event.target.value })}
                />
              )}
              {chosen?.type === "rest" && (
                <input {...exact} aria-label={`Address of ${e.name}`} placeholder="added to the address, such as invoices/{no}" value={e.path} onChange={(event) => change(i, { path: event.target.value })} />
              )}
              {chosen && !database && (
                <input {...exact} aria-label={`Where ${e.name} is`} placeholder="where the rows are, such as data.items" value={e.records} onChange={(event) => change(i, { records: event.target.value })} />
              )}
            </div>
          ))}
          <button type="button" onClick={() => setDraft({ ...draft, entries: [...draft.entries, entry()] })}>
            Add data
          </button>
          <strong>Batch</strong>
          <label className="check">
            <input type="checkbox" checked={draft.batch !== undefined} onChange={(e) => batching(e.target.checked)} />
            One PDF for each row of a query
          </label>
          {draft.batch && (
            <div className="entry">
              {(database || (!chosen && draft.batch.sql)) && (
                <textarea
                  {...exact}
                  aria-label="Query of the batch"
                  rows={3}
                  placeholder={
                    pipeline
                      ? '{"collection": "invoices", "pipeline": [{"$match": {"month": :month}}]}'
                      : "select no as invoice_no, mail from invoices where month = :month"
                  }
                  value={draft.batch.sql}
                  onChange={(e) => batched({ sql: e.target.value })}
                />
              )}
              {chosen?.type === "rest" && (
                <input {...exact} aria-label="Address of the batch" placeholder="added to the address, such as invoices" value={draft.batch.path} onChange={(e) => batched({ path: e.target.value })} />
              )}
              {chosen && !database && (
                <input {...exact} aria-label="Where the batch's rows are" placeholder="where the rows are, such as data.items" value={draft.batch.records} onChange={(e) => batched({ records: e.target.value })} />
              )}
              <p className="empty">Each column of a row fills the parameter of the same name. These three are optional:</p>
              <label>
                Column that names each PDF
                <input {...exact} placeholder="such as invoice_no" value={draft.batch.name} onChange={(e) => batched({ name: e.target.value })} />
              </label>
              <label>
                Column of email addresses
                <input {...exact} placeholder="such as mail" value={draft.batch.email ?? ""} onChange={(e) => batched({ email: e.target.value })} />
              </label>
              <label>
                Column of PDF passwords
                <input {...exact} placeholder="such as tax_id" value={draft.batch.password ?? ""} onChange={(e) => batched({ password: e.target.value })} />
              </label>
            </div>
          )}
          <button type="button" disabled={!ready} onClick={() => void run(false)}>
            Preview
          </button>
          <button type="button" disabled={!ready} onClick={() => void run(true)}>
            Refresh data
          </button>
        </>
      )}
      <button type="button" disabled={busy || !changed} onClick={() => void save()}>
        Save data settings
      </button>
      {problem && <p role="alert">{problem}</p>}
      {message && <p role="status">{message}</p>}
      {preview && <pre aria-label="Preview">{preview}</pre>}
      {draft.connection && <p className="empty">Saved as report.toml beside the document, for every document of that folder.</p>}
    </section>
  );
}
