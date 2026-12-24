import { useEffect, useState, type FormEvent } from "react";
import type { Named } from "./api";

/** How many are shown at once; searching narrows them down. */
const SHOWN = 300;

const recentKey = (emoji: boolean) => (emoji ? "recentEmoji" : "recentSymbols");

export function recent(emoji: boolean): Named[] {
  try {
    return JSON.parse(localStorage.getItem(recentKey(emoji)) ?? "[]");
  } catch {
    return [];
  }
}

/** Those whose name has every word typed, or that are the character typed. */
export function matching(all: Named[], query: string): Named[] {
  const words = query.toLowerCase().split(/[\s.]+/).filter(Boolean);
  return all.filter((s) => s.value === query || words.every((w) => s.name.toLowerCase().includes(w)));
}

interface PickerProps {
  emoji: boolean;
  load: () => Promise<Named[]>;
  pick: (value: string) => void;
  close: () => void;
}

export function SymbolPicker({ emoji, load, pick, close }: PickerProps) {
  const [all, setAll] = useState<Named[]>([]);
  const [query, setQuery] = useState("");
  useEffect(() => void load().then(setAll), [emoji]);
  const choose = (chosen: Named) => {
    const next = [chosen, ...recent(emoji).filter((s) => s.value !== chosen.value)].slice(0, 16);
    localStorage.setItem(recentKey(emoji), JSON.stringify(next));
    pick(chosen.value);
    close();
  };
  const found = matching(all, query);
  const grid = (list: Named[]) => (
    <div className="symbols">
      {list.map((s) => (
        <button key={s.name} type="button" title={s.name} aria-label={s.name} onClick={() => choose(s)}>
          {s.value}
        </button>
      ))}
    </div>
  );
  const title = emoji ? "Emoji" : "Symbol";
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <div className="dialog picker" role="dialog" aria-label={title}>
        <h2>{title}</h2>
        <input
          autoFocus
          aria-label="Search"
          placeholder="Search by name, such as arrow or heart"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && found[0] && choose(found[0])}
        />
        {!query && recent(emoji).length > 0 && (
          <>
            <strong>Recently used</strong>
            {grid(recent(emoji))}
          </>
        )}
        {grid(found.slice(0, SHOWN))}
        {found.length > SHOWN && <p className="hint">Search to see the other {found.length - SHOWN}.</p>}
        <div className="buttons">
          <button type="button" onClick={close}>
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}

export function LinkDialog({ selected, insert, close }: {
  /** Whether text is selected to become the link. */
  selected: boolean;
  insert: (url: string, text: string) => void;
  close: () => void;
}) {
  const [url, setUrl] = useState("");
  const [text, setText] = useState("");
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!url.trim()) return;
    insert(url.trim(), text);
    close();
  };
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog" role="dialog" aria-label="Link" onSubmit={submit}>
        <h2>Link</h2>
        <label>
          Address
          <input autoFocus value={url} placeholder="https://" onChange={(e) => setUrl(e.target.value)} />
        </label>
        {!selected && (
          <label>
            Text
            <input value={text} placeholder="The address" onChange={(e) => setText(e.target.value)} />
          </label>
        )}
        <div className="buttons">
          <button type="button" onClick={close}>
            Cancel
          </button>
          <button type="submit" disabled={!url.trim()}>
            Insert
          </button>
        </div>
      </form>
    </div>
  );
}
