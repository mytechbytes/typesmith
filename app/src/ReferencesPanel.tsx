import { escapeMarkup, isPlain, plainText } from "./pictures";
import { CONTENTS, numbered, type Contents, type References } from "./references";

interface Props {
  found: References;
  /** The end of a note just inserted, whose box takes the typing. */
  focus: number | null;
  change: (op: object) => void;
  addContents: (kind: Contents["kind"]) => void;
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
export function ReferencesPanel({ found, focus, change, addContents, go, disabled }: Props) {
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
    </div>
  );
}
