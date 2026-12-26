import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState, type FormEvent } from "react";
import {
  KINDS,
  blank,
  parseHeaders,
  secretLabel,
  writeHeaders,
  type AuthKind,
  type Connection,
  type Kind,
  type Saved,
  type Source,
} from "./connections";

interface Props {
  close: () => void;
}

/** Names, addresses and data are typed exactly, with no help from the system. */
const exact = { autoCapitalize: "none", autoCorrect: "off", spellCheck: false };

const NEW: Connection = { name: "", ...blank("json") };

/** The list of saved connections, and the one being edited. */
export function ConnectionsDialog({ close }: Props) {
  const [list, setList] = useState<Saved[]>([]);
  /** The saved name of the connection being edited; none for a new one. */
  const [previous, setPrevious] = useState<string | null>(null);
  const [draft, setDraft] = useState<Connection>(NEW);
  const [headers, setHeaders] = useState("");
  const [secret, setSecret] = useState("");
  const [message, setMessage] = useState("");
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const [removing, setRemoving] = useState(false);

  const saved = list.find((s) => s.connection.name === previous);
  const changed = !saved || secret !== "" || JSON.stringify(saved.connection) !== JSON.stringify(draft);
  const label = secretLabel(draft);

  const load = () => invoke<Saved[]>("connection_list").then(setList);
  useEffect(() => void load().catch((error) => setProblem(String(error))), []);

  const show = (connection: Connection, name: string | null) => {
    setDraft(connection);
    setPrevious(name);
    setHeaders(connection.type === "rest" ? writeHeaders(connection.headers) : "");
    setSecret("");
    setMessage("");
    setProblem("");
    setRemoving(false);
  };

  const alter = (patch: Partial<Source> & { name?: string }) => {
    setDraft((old) => ({ ...old, ...patch }) as Connection);
    setMessage("");
    setRemoving(false);
  };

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

  const given = { connection: draft, secret: secret || null, previous };

  const save = (event: FormEvent) => {
    event.preventDefault();
    void ask(async () => {
      await invoke("connection_save", given);
      await load();
      setPrevious(draft.name);
      setSecret("");
      setMessage("Saved.");
    });
  };

  const test = () =>
    ask(async () => {
      await invoke("connection_test", given);
      setMessage("The connection works.");
    });

  const remove = () =>
    ask(async () => {
      await invoke("connection_delete", { name: previous });
      await load();
      show(NEW, null);
    });

  const pick = (kind: "json" | "csv" | "sqlite") =>
    ask(async () => {
      const path = await invoke<string | null>("connection_file", { kind });
      if (path) alter({ path });
    });

  const text = (label: string, value: string, set: (value: string) => void, more: object = {}) => (
    <label>
      {label}
      <input {...exact} value={value} onChange={(e) => set(e.target.value)} {...more} />
    </label>
  );

  const file = (path: string, kind: "json" | "csv" | "sqlite") => (
    <div className="row">
      {text("File", path, (path) => alter({ path }))}
      <button type="button" disabled={busy} onClick={() => pick(kind)}>
        Choose…
      </button>
    </div>
  );

  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && !busy && close()}>
      <div className="dialog connections" role="dialog" aria-label="Connections">
        <h2>Connections</h2>
        <div className="columns">
          <nav aria-label="Saved connections">
            <button type="button" disabled={busy} aria-pressed={!previous} onClick={() => show(NEW, null)}>
              New connection
            </button>
            {list.map(({ connection }) => (
              <button
                type="button"
                key={connection.name}
                disabled={busy}
                aria-pressed={previous === connection.name}
                onClick={() => show(connection, connection.name)}
              >
                <strong>{connection.name}</strong>
                <small>{KINDS.find((k) => k.kind === connection.type)?.label}</small>
              </button>
            ))}
          </nav>
          <form onSubmit={save}>
            {text("Name", draft.name, (name) => alter({ name }), { placeholder: "billing", autoFocus: true })}
            <label>
              Type
              <select value={draft.type} onChange={(e) => show({ name: draft.name, ...blank(e.target.value as Kind) }, previous)}>
                {KINDS.map((k) => (
                  <option key={k.kind} value={k.kind}>
                    {k.label}
                  </option>
                ))}
              </select>
            </label>

            {draft.type === "json" && (
              <>
                {file(draft.path, "json")}
                {!draft.path && (
                  <label className="stacked">
                    Or type the JSON here
                    <textarea {...exact} rows={6} value={draft.text} onChange={(e) => alter({ text: e.target.value })} />
                  </label>
                )}
              </>
            )}

            {draft.type === "csv" && (
              <>
                {file(draft.path, "csv")}
                {text("Separator", draft.delimiter, (delimiter) => alter({ delimiter }), { maxLength: 2 })}
                <label>
                  <input type="checkbox" checked={draft.header} onChange={(e) => alter({ header: e.target.checked })} />
                  The first row names the columns
                </label>
                <label>
                  <input type="checkbox" checked={draft.numbers} onChange={(e) => alter({ numbers: e.target.checked })} />
                  Read plain numbers as numbers
                </label>
              </>
            )}

            {draft.type === "rest" && (
              <>
                {text("Address", draft.url, (url) => alter({ url }))}
                <label>
                  Method
                  <select value={draft.method} onChange={(e) => alter({ method: e.target.value as "GET" | "POST" })}>
                    <option>GET</option>
                    <option>POST</option>
                  </select>
                </label>
                <label>
                  Sign in
                  <select
                    value={draft.auth.kind}
                    onChange={(e) => {
                      const kind = e.target.value as AuthKind;
                      alter({
                        auth:
                          kind === "basic" ? { kind, user: "" } : kind === "header" ? { kind, name: "X-API-Key" } : { kind },
                      });
                    }}
                  >
                    <option value="none">None</option>
                    <option value="basic">User and password</option>
                    <option value="bearer">Bearer token</option>
                    <option value="header">Key in a header</option>
                  </select>
                </label>
                {draft.auth.kind === "basic" && text("User", draft.auth.user, (user) => alter({ auth: { kind: "basic", user } }))}
                {draft.auth.kind === "header" &&
                  text("Header name", draft.auth.name, (name) => alter({ auth: { kind: "header", name } }))}
              </>
            )}

            {draft.type === "sqlite" && file(draft.path, "sqlite")}

            {(draft.type === "postgres" || draft.type === "mysql" || draft.type === "sqlserver" || draft.type === "oracle" || draft.type === "mongodb") && (
              <>
                {text("Host", draft.host, (host) => alter({ host }))}
                {draft.type === "mongodb" && (
                  <label>
                    <input type="checkbox" checked={draft.srv} onChange={(e) => alter({ srv: e.target.checked, tls: e.target.checked || draft.tls })} />
                    The host names a cluster's address records (mongodb+srv)
                  </label>
                )}
                {!(draft.type === "mongodb" && draft.srv) && (
                  <label>
                    Port
                    <input
                      type="number"
                      min={1}
                      max={65535}
                      value={draft.port}
                      onChange={(e) => alter({ port: Number(e.target.value) })}
                    />
                  </label>
                )}
                {text(draft.type === "oracle" ? "Service name" : "Database", draft.database, (database) => alter({ database }))}
                {text("User", draft.user, (user) => alter({ user }), draft.type === "mongodb" ? { placeholder: "empty if it asks for no sign-in" } : {})}
                {draft.type === "mongodb" && draft.user && text("User is known to", draft.auth_source, (auth_source) => alter({ auth_source }), { placeholder: "admin" })}
                <label>
                  <input type="checkbox" checked={draft.tls} onChange={(e) => alter({ tls: e.target.checked })} />
                  Encrypt and check the server's certificate{draft.type === "oracle" && " (TCPS, usually port 2484)"}
                </label>
                {draft.tls &&
                  text("Extra certificate file", draft.ca_file, (ca_file) => alter({ ca_file }), {
                    placeholder: draft.type === "oracle" ? "a wallet's ewallet.pem (optional)" : "optional",
                  })}
                {draft.type === "oracle" && (
                  <p className="hint">Reports are read in a read-only transaction. Still give a user that can only read.</p>
                )}
                {draft.type === "sqlserver" && (
                  <p className="hint">
                    SQL Server has no read-only transaction. Reports are rolled back, but give a login that can only read.
                  </p>
                )}
                {draft.type === "mongodb" && <p className="hint">Give a user with the read role. Stages that write are refused.</p>}
              </>
            )}

            {label &&
              text(label, secret, setSecret, {
                type: "password",
                autoComplete: "off",
                placeholder: saved?.has_secret ? "saved in the keychain" : "",
              })}

            {draft.type === "rest" && (
              <>
                <label className="stacked">
                  Headers, one per line
                  <textarea
                    {...exact}
                    rows={2}
                    value={headers}
                    placeholder="Accept-Language: en"
                    onChange={(e) => {
                      setHeaders(e.target.value);
                      alter({ headers: parseHeaders(e.target.value) });
                    }}
                  />
                </label>
                {draft.method === "POST" && (
                  <label className="stacked">
                    Body (JSON)
                    <textarea {...exact} rows={3} value={draft.body} onChange={(e) => alter({ body: e.target.value })} />
                  </label>
                )}
                {text("Rows are at", draft.records, (records) => alter({ records }), { placeholder: "data.items (optional)" })}
              </>
            )}

            <div className="buttons">
              {previous && (
                <button type="button" disabled={busy} onClick={removing ? remove : () => setRemoving(true)}>
                  {removing ? `Delete ${previous}?` : "Delete"}
                </button>
              )}
              <button type="button" disabled={busy} onClick={test}>
                Test
              </button>
              <button type="submit" disabled={busy || !draft.name || !changed}>
                Save
              </button>
            </div>

          </form>
        </div>
        {problem && <p role="alert">{problem}</p>}
        {message && <p role="status">{message}</p>}
        <div className="buttons">
          <button type="button" disabled={busy} onClick={close}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
