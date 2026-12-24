import { escapeMarkup, isPlain, plainText } from "./pictures";
import { useState } from "react";
import { CONTENTS, TARGETS, numbered, shows, type Contents, type References, type Show } from "./references";

interface Props {
  found: References;
  /** The end of a note just inserted, whose box takes the typing. */
  focus: number | null;
  change: (op: object) => void;
  addContents: (kind: Contents["kind"]) => void;
  /** Makes a change at the caret. */
  atCaret: (op: object) => void;
  go: (at: number) => void;
  disabled: boolean;
}

/** Plain words are shown and written as words; markup as it stands. */
const shown = (markup: string) => (isPlain(markup) ? plainText(markup) : markup);
const written = (was: string, value: string) => (isPlain(was) ? escapeMarkup(value) : value);

const blurOnEnter = (e: React.KeyboardEvent<HTMLElement>) => {
  if (e.key !== "Enter" || e.shiftKey) return;
  e.preventDefault();
  e.currentTarget.blur();
};

/** The contents lists and notes of the document. */
export function ReferencesPanel({ found, focus, change, addContents, atCaret, go, disabled }: Props) {
  const [target, setTarget] = useState("");
  const [show, setShow] = useState<Show>("number");
  const [bookmark, setBookmark] = useState("");
  const chosen = found.targets.find((t) => String(t.from) === target);
  const offered = shows(chosen?.kind);
  const picked = offered.some(([value]) => value === show) ? show : offered[0][0];
  const bookmarks = found.targets.filter((t) => t.kind === "bookmark");
  const { headings, chapters } = found.numbering;
  const number = (headings: boolean, chapters: boolean) => change({ op: "numbering", headings, chapters });
  const addBookmark = () => {
    if (!bookmark.trim()) return;
    atCaret({ op: "bookmark", name: bookmark.trim() });
    setBookmark("");
  };

  return (
    <div className="code-panel" data-keeps-focus>
      <label>
        Add a list
        <select
          aria-label="Add a list"
          value=""
          disabled={disabled}
          onChange={(e) => addContents(e.target.value as Contents["kind"])}
        >
          <option value="">Choose…</option>
          {Object.entries(CONTENTS).map(([kind, name]) => (
            <option key={kind} value={kind}>
              {name}
            </option>
          ))}
        </select>
      </label>
      {found.contents.length + found.notes.length === 0 && (
        <p className="hint">Contents and notes you add are listed here.</p>
      )}
      {found.contents.map((item) => {
        const set = (title: string | null, depth: number | null) =>
          change({ op: "changeContents", at: item.from, title, depth });
        return (
          <section key={`${item.from} ${item.title} ${item.depth}`}>
            <button className="code-title" onClick={() => go(item.from)} title="Show in Source view">
              <small>{CONTENTS[item.kind]}</small>
            </button>
            <label>
              Title
              <input
                placeholder="Automatic"
                defaultValue={shown(item.title ?? "")}
                onKeyDown={blurOnEnter}
                onBlur={(e) => {
                  const value = e.currentTarget.value;
                  if (value !== shown(item.title ?? "")) set(written(item.title ?? "", value) || null, item.depth);
                }}
              />
            </label>
            {item.kind === "headings" && (
              <label>
                Levels
                <select value={item.depth ?? ""} onChange={(e) => set(item.title, Number(e.target.value) || null)}>
                  <option value="">All</option>
                  {[1, 2, 3, 4, 5, 6].map((level) => (
                    <option key={level} value={level}>
                      {level}
                    </option>
                  ))}
                </select>
              </label>
            )}
            <div className="code-buttons">
              <button onClick={() => change({ op: "remove", at: item.from })}>Remove</button>
            </div>
          </section>
        );
      })}
      {numbered(found.notes).map((note) => (
        <section key={`${note.kind} ${note.from} ${note.text}`}>
          <button className="code-title" onClick={() => go(note.from)} title="Show in Source view">
            <small>
              {note.kind === "foot" ? "Footnote" : "Endnote"} {note.number}
            </small>
          </button>
          <textarea
            className="note-text"
            aria-label="Note text"
            placeholder="Type the note"
            rows={2}
            autoFocus={note.to === focus}
            defaultValue={shown(note.text)}
            onKeyDown={blurOnEnter}
            onBlur={(e) => {
              const value = e.currentTarget.value;
              if (value !== shown(note.text)) change({ op: "changeNote", at: note.from, text: written(note.text, value) });
            }}
          />
          <div className="code-buttons">
            <button onClick={() => change({ op: "remove", at: note.from })}>Remove</button>
          </div>
        </section>
      ))}
      <section>
        <small>Cross-reference</small>
        <label>
          To
          <select aria-label="Refer to" value={chosen ? target : ""} onChange={(e) => setTarget(e.target.value)}>
            <option value="">Choose…</option>
            {Object.entries(TARGETS).map(([kind, name]) => {
              const within = found.targets.filter((t) => t.kind === kind);
              return within.length ? (
                <optgroup key={kind} label={name}>
                  {within.map((t) => (
                    <option key={t.from} value={t.from}>
                      {shown(t.title) || "Untitled"}
                    </option>
                  ))}
                </optgroup>
              ) : null;
            })}
          </select>
        </label>
        <label>
          Show
          <select aria-label="Show" value={picked} onChange={(e) => setShow(e.target.value as Show)}>
            {offered.map(([value, name]) => (
              <option key={value} value={value}>
                {name}
              </option>
            ))}
          </select>
        </label>
        <div className="code-buttons">
          <button disabled={!chosen} onClick={() => chosen && atCaret({ op: "link", target: chosen.from, show: picked })}>
            Insert at the caret
          </button>
        </div>
        {found.links.map((link) => (
          <div key={link.from} className="reference-row">
            <button className="code-title" onClick={() => go(link.from)} title="Show in Source view">
              <code className={link.broken ? "broken" : undefined}>
                {link.broken ? "Missing: " : ""}
                {link.name} · {link.show}
              </code>
            </button>
            <button onClick={() => change({ op: "remove", at: link.from })}>Remove</button>
          </div>
        ))}
      </section>
      <section>
        <small>Bookmarks</small>
        <div className="reference-row">
          <input
            aria-label="Bookmark name"
            placeholder="Name, no spaces"
            autoCapitalize="off"
            autoCorrect="off"
            value={bookmark}
            onChange={(e) => setBookmark(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && addBookmark()}
          />
          <button disabled={disabled || !bookmark.trim()} onClick={addBookmark}>
            Add
          </button>
        </div>
        {bookmarks.map((mark) => {
          const uses = found.links.filter((l) => l.name === mark.name).length;
          return (
            <div key={`${mark.from} ${mark.name}`} className="reference-row">
              <input
                aria-label={`Rename bookmark ${mark.name}`}
                autoCapitalize="off"
                autoCorrect="off"
                defaultValue={mark.title}
                onKeyDown={blurOnEnter}
                onBlur={(e) => {
                  const to = e.currentTarget.value.trim();
                  if (to && to !== mark.name) change({ op: "rename", name: mark.name, to });
                }}
              />
              <button onClick={() => change({ op: "removeBookmark", name: mark.name })}>
                {uses ? `Remove with ${uses} reference${uses > 1 ? "s" : ""}` : "Remove"}
              </button>
            </div>
          );
        })}
      </section>
      <section>
        <small>Numbering</small>
        <label>
          <input type="checkbox" checked={headings} disabled={disabled || chapters} onChange={(e) => number(e.target.checked, false)} />
          Number headings
        </label>
        <label>
          Figures and tables
          <select
            aria-label="Figure and table numbering"
            value={chapters ? "chapters" : "running"}
            disabled={disabled}
            onChange={(e) => number(headings, e.target.value === "chapters")}
          >
            <option value="running">1, 2, 3</option>
            <option value="chapters">By chapter: 2.1</option>
          </select>
        </label>
      </section>
    </div>
  );
}
