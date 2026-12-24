import { useEffect, useRef } from "react";
import { AuthorFilter } from "./AuthorFilter";
import { describeChange, type Tracked, type Tracking } from "./changes";

interface Props {
  tracked: Tracking;
  author: string;
  setAuthor: (name: string) => void;
  change: (op: object) => void;
  toggle: () => void;
  go: (item: Tracked) => void;
  /** The change clicked on the page. */
  active: number | null;
  cleanCopy: () => void;
  disabled: boolean;
  names: string[];
  from: string;
  setFrom: (name: string) => void;
}

export function ChangesPanel({ tracked, author, setAuthor, change, toggle, go, active, cleanCopy, disabled, names, from, setFrom }: Props) {
  const shown = tracked.changes.filter((c) => !from || c.author === from);
  const all = from ? { author: from } : {};
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current?.querySelector(".active")?.scrollIntoView({ block: "nearest" });
  }, [active]);

  return (
    <div className="code-panel" data-keeps-focus ref={list}>
      <label>
        <input type="checkbox" checked={tracked.on} disabled={disabled} onChange={toggle} />
        Track changes
      </label>
      <label>
        Your name
        <input autoCorrect="off" value={author} onChange={(e) => setAuthor(e.target.value)} />
      </label>
      {tracked.on && !author.trim() && <p className="hint">Changes are signed. Enter your name.</p>}
      {tracked.on && <p className="hint">Text typed in Source view is not tracked.</p>}
      <AuthorFilter names={names} value={from} set={setFrom} />
      {shown.length === 0 ? (
        <p className="hint">No changes waiting.</p>
      ) : (
        <div className="code-buttons">
          <button onClick={() => change({ op: "acceptAll", ...all })}>{from ? "Accept shown" : "Accept all"}</button>
          <button onClick={() => change({ op: "rejectAll", ...all })}>{from ? "Reject shown" : "Reject all"}</button>
        </div>
      )}
      {shown.map((item) => (
        <section key={item.id} className={item.id === active ? "comment active" : "comment"}>
          <button className="code-title" onClick={() => go(item)} title="Go to this place">
            <span className="comment-text">{describeChange(item)}</span>
          </button>
          <small>
            {item.author || "Unknown author"} · {item.date}
          </small>
          <div className="code-buttons">
            <button onClick={() => change({ op: "accept", id: item.id })}>Accept</button>
            <button onClick={() => change({ op: "reject", id: item.id })}>Reject</button>
          </div>
        </section>
      ))}
      {tracked.changes.length > 0 && (
        <div className="code-buttons">
          <button onClick={cleanCopy}>Save a clean copy…</button>
        </div>
      )}
    </div>
  );
}
