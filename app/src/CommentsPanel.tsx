import { useEffect, useRef, useState } from "react";
import { AuthorFilter } from "./AuthorFilter";
import { bySomeone, type Comment, type Message } from "./comments";

interface Props {
  found: Comment[];
  author: string;
  setAuthor: (name: string) => void;
  /** Comments on the selection, or on the caret. */
  add: (text: string) => void;
  change: (op: object) => void;
  reply: (id: number, text: string) => void;
  go: (comment: Comment) => void;
  /** The thread clicked on the page. */
  active: number | null;
  /** Raised to put the keyboard in the box for a new comment. */
  focusNew: number;
  cleanCopy: () => void;
  disabled: boolean;
  names: string[];
  from: string;
  setFrom: (name: string) => void;
}

/** A box and a button, emptied once its words are taken. */
function Write({ label, value = "", done, cancel, disabled, focus }: {
  label: string;
  value?: string;
  done: (text: string) => void;
  cancel?: () => void;
  disabled?: boolean;
  focus?: number;
}) {
  const [text, setText] = useState(value);
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (focus) box.current?.focus();
  }, [focus]);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        done(text.trim());
        setText("");
      }}
    >
      <textarea ref={box} aria-label={label} placeholder={label} rows={2} value={text} onChange={(e) => setText(e.target.value)} />
      <div className="code-buttons">
        <button type="submit" disabled={disabled || !text.trim()}>
          {label}
        </button>
        {cancel && (
          <button type="button" onClick={cancel}>
            Cancel
          </button>
        )}
      </div>
    </form>
  );
}

function Said({ message }: { message: Message }) {
  return (
    <>
      <small>
        {message.author} · {message.date}
      </small>
      <span className="comment-text">{message.text}</span>
    </>
  );
}

export function CommentsPanel({ found, author, setAuthor, add, change, reply, go, active, focusNew, cleanCopy, disabled, names, from, setFrom }: Props) {
  const [resolved, setResolved] = useState(false);
  /** The message being edited, or the thread being replied to. */
  const [open, setOpen] = useState<{ id: number; reply: number | null; answering: boolean } | null>(null);
  const shown = found.filter((c) => c.id === active || ((resolved || !c.resolved) && bySomeone(c, from)));
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current?.querySelector(".active")?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const message = (item: Comment, said: Message, at: number | null) =>
    open?.id === item.id && !open.answering && open.reply === at ? (
      <Write
        label="Save"
        value={said.text}
        done={(text) => {
          change({ op: "change", id: item.id, reply: at, text });
          setOpen(null);
        }}
        cancel={() => setOpen(null)}
      />
    ) : (
      <>
        <Said message={said} />
        <div className="code-buttons">
          <button onClick={() => setOpen({ id: item.id, reply: at, answering: false })}>Edit</button>
          <button onClick={() => change({ op: "delete", id: item.id, reply: at })}>Delete</button>
        </div>
      </>
    );

  return (
    <div className="code-panel" data-keeps-focus ref={list}>
      <label>
        Your name
        <input autoCorrect="off" value={author} onChange={(e) => setAuthor(e.target.value)} />
      </label>
      {!author.trim() && <p className="hint">Comments are signed. Enter your name once.</p>}
      <Write label="Add comment" done={add} disabled={disabled || !author.trim()} focus={focusNew} />
      <AuthorFilter names={names} value={from} set={setFrom} />
      {found.some((c) => c.resolved) && (
        <label>
          <input type="checkbox" checked={resolved} onChange={(e) => setResolved(e.target.checked)} />
          Show resolved
        </label>
      )}
      {shown.length === 0 && <p className="hint">No open comments.</p>}
      {shown.map((item) => (
        <section key={item.id} className={item.id === active ? "comment active" : "comment"}>
          <button className="code-title" onClick={() => go(item)} title="Go to this place">
            <em>{item.quote ? `“${item.quote}”` : "On a spot"}</em>
          </button>
          {message(item, item, null)}
          {item.replies.map((said, at) => (
            <div key={at} className="comment-reply">
              {message(item, said, at)}
            </div>
          ))}
          {open?.id === item.id && open.answering ? (
            <Write
              label="Reply"
              disabled={!author.trim()}
              done={(text) => {
                reply(item.id, text);
                setOpen(null);
              }}
              cancel={() => setOpen(null)}
            />
          ) : (
            <div className="code-buttons">
              <button onClick={() => setOpen({ id: item.id, reply: null, answering: true })}>Reply</button>
              <button onClick={() => change({ op: "resolve", id: item.id, resolved: !item.resolved })}>
                {item.resolved ? "Reopen" : "Resolve"}
              </button>
            </div>
          )}
        </section>
      ))}
      {found.length > 0 && (
        <div className="code-buttons">
          <button onClick={cleanCopy}>Save a copy without comments…</button>
        </div>
      )}
    </div>
  );
}
