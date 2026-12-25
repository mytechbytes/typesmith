import { useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";

interface Param {
  name: string;
  type: "text" | "number" | "boolean" | "date";
  required: boolean;
}

interface Published {
  answer: {
    template: string;
    version: string;
    draft: boolean;
    /** "pending" while it waits to be approved. */
    state?: string;
    example: unknown;
    params: Param[];
    warnings: string[];
  };
  files: string[];
  fonts: string[];
}

export interface Secret {
  key: string;
  password: string;
}

interface Props {
  id: number;
  /** The document's file name, without its ending. */
  name: string;
  /** Kept by the window until the app closes. */
  secret: { current: Secret };
  /** Replaces the document's sample data. */
  keepData: (json: string) => void;
  close: () => void;
}

const SERVER = "typesmith.server";
const USER = "typesmith.user";
const WITH_KEY = "typesmith.publishWithKey";

/** A file name made fit to be a template name. */
export const templateName = (name: string) => name.trim().replace(/[^A-Za-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "");

/** What was typed, as the value the server expects; empty is left out. */
export function paramValues(params: Param[], typed: Record<string, string>) {
  const values: Record<string, unknown> = {};
  for (const { name, type } of params) {
    const text = typed[name]?.trim() ?? "";
    if (!text) continue;
    if (type === "number") values[name] = Number.isFinite(Number(text)) ? Number(text) : text;
    else if (type === "boolean") values[name] = text === "true" ? true : text === "false" ? false : text;
    else values[name] = text;
  }
  return values;
}

export function PublishDialog({ id, name, secret, keepData, close }: Props) {
  const [server, setServer] = useState(() => localStorage.getItem(SERVER) ?? "http://127.0.0.1:8080");
  const [withKey, setWithKey] = useState(() => localStorage.getItem(WITH_KEY) === "yes");
  const [user, setUser] = useState(() => localStorage.getItem(USER) ?? "");
  const [key, setKey] = useState(secret.current.key);
  const [password, setPassword] = useState(secret.current.password);
  const [template, setTemplate] = useState(() => templateName(name));
  const [version, setVersion] = useState("");
  const [draft, setDraft] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [done, setDone] = useState<Published | null>(null);
  const [typed, setTyped] = useState<Record<string, string>>({});
  const [data, setData] = useState("");
  const [kept, setKept] = useState(false);

  const who = withKey ? { server, key } : { server, user, password };
  const target = { ...who, name: template, version };
  const ask = async (work: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  const publish = (event: FormEvent) => {
    event.preventDefault();
    void ask(async () => {
      setDone(null);
      setData("");
      localStorage.setItem(SERVER, server);
      localStorage.setItem(WITH_KEY, withKey ? "yes" : "no");
      if (!withKey) localStorage.setItem(USER, user);
      secret.current = { key, password };
      setDone(await invoke<Published>("publish_document", { id, target, draft }));
    });
  };
  const fetchData = () =>
    ask(async () => {
      setKept(false);
      const answer = done!.answer;
      // The version that was published, whatever the fields now say.
      const published = { ...who, name: answer.template, version: answer.version };
      setData(await invoke<string>("published_data", { target: published, params: paramValues(answer.params, typed) }));
    });
  const unsafe = /^http:\/\/(?!(127\.0\.0\.1|localhost|\[::1\])([:/]|$))/.test(server.trim());

  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog publish" role="dialog" aria-label="Publish" onSubmit={publish}>
        <h2>Publish</h2>
        <label>
          Server
          <input value={server} onChange={(e) => setServer(e.target.value)} required />
        </label>
        <label>
          Sign in with
          <select value={withKey ? "key" : "password"} onChange={(e) => setWithKey(e.target.value === "key")}>
            <option value="password">Username and password</option>
            <option value="key">Key</option>
          </select>
        </label>
        {withKey ? (
          <label>
            Publish key
            <input type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} required />
          </label>
        ) : (
          <>
            <label>
              Username
              <input autoCapitalize="none" autoCorrect="off" spellCheck={false} value={user} onChange={(e) => setUser(e.target.value)} required />
            </label>
            <label>
              Password
              <input type="password" autoComplete="off" value={password} onChange={(e) => setPassword(e.target.value)} required />
            </label>
          </>
        )}
        {unsafe && (
          <p className="problem">This address is not encrypted: others on the network could read what you type.</p>
        )}
        <label>
          Template name
          <input autoCapitalize="none" autoCorrect="off" spellCheck={false} value={template} onChange={(e) => setTemplate(e.target.value)} required />
        </label>
        <label>
          Version
          <input autoFocus placeholder="1.0.0" value={version} onChange={(e) => setVersion(e.target.value)} required />
        </label>
        <label>
          <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} />
          Draft, which does not become the active version
        </label>
        {error && <p className="problem">{error}</p>}
        {done && (
          <>
            <h3>
              {done.answer.draft ? "Saved as a draft" : done.answer.state === "pending" ? "Sent for approval" : "Published"}:{" "}
              {done.answer.template} {done.answer.version}
            </h3>
            {done.answer.state === "pending" && (
              <p>It is not used until an approver accepts it on the server. The version in use stays as it was.</p>
            )}
            {done.answer.warnings.map((w) => (
              <p className="problem" key={w}>
                {w}
              </p>
            ))}
            <p>Sent: {done.files.join(", ")}</p>
            {done.fonts.length > 0 && <p>Fonts of this computer that were included: {done.fonts.join(", ")}</p>}
            <h3>Example request</h3>
            <textarea readOnly rows={8} value={JSON.stringify(done.answer.example, null, 2)} />
            {done.answer.params.length > 0 && (
              <>
                <h3>Data from the server</h3>
                {done.answer.params.map((p) => (
                  <label key={p.name}>
                    {p.name}
                    {p.required ? " *" : ""}
                    <input
                      placeholder={p.type}
                      value={typed[p.name] ?? ""}
                      onChange={(e) => setTyped({ ...typed, [p.name]: e.target.value })}
                    />
                  </label>
                ))}
                <button type="button" disabled={busy} onClick={() => void fetchData()}>
                  Get data
                </button>
                {data && (
                  <>
                    <textarea readOnly rows={8} value={data} />
                    <p>This is real data. Using it as sample data writes it to a file beside the document.</p>
                    <button
                      type="button"
                      onClick={() => {
                        keepData(data);
                        setKept(true);
                      }}
                    >
                      {kept ? "Used as sample data" : "Use as sample data"}
                    </button>
                  </>
                )}
              </>
            )}
          </>
        )}
        <div className="buttons">
          <button type="button" onClick={close}>
            Close
          </button>
          <button type="submit" disabled={busy}>
            {busy ? "Working…" : "Publish"}
          </button>
        </div>
      </form>
    </div>
  );
}
