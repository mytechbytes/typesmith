import { Search } from "lucide-react";
import { useState, type KeyboardEvent, type RefObject } from "react";
import { search, type Entry } from "./search";

interface Props {
  hasDocument: boolean;
  input: RefObject<HTMLInputElement | null>;
  run: (entry: Entry) => void;
}

export function CommandSearch({ hasDocument, input, run }: Props) {
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const found = search(query);
  const usable = (entry: Entry) => entry.later === undefined && (hasDocument || !entry.needsDocument);
  const choose = (entry: Entry) => {
    if (!usable(entry)) return;
    setQuery("");
    input.current?.blur();
    run(entry);
  };
  const keys = (event: KeyboardEvent) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      if (found.length) setAt((i) => (i + step + found.length) % found.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (found[at]) choose(found[at]);
    } else if (event.key === "Escape") {
      setQuery("");
      input.current?.blur();
    }
  };

  return (
    <div className="command-search" data-keeps-focus>
      <Search size={13} />
      <input
        ref={input}
        role="combobox"
        aria-label="Search tools"
        aria-expanded={found.length > 0}
        aria-controls="command-results"
        placeholder="Search tools"
        autoCorrect="off"
        spellCheck={false}
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setAt(0);
        }}
        onKeyDown={keys}
        onBlur={() => setQuery("")}
      />
      {query.trim() && (
        <ul id="command-results" role="listbox" onMouseDown={(event) => event.preventDefault()}>
          {found.length === 0 && <li className="hint">Nothing found.</li>}
          {found.map((entry, i) => (
            <li
              key={entry.path.join("/")}
              role="option"
              aria-selected={i === at}
              aria-disabled={!usable(entry) || undefined}
              onMouseEnter={() => setAt(i)}
              onClick={() => choose(entry)}
            >
              {entry.path.join(" → ")}
              {entry.later !== undefined && <small> arrives in Phase {entry.later}</small>}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
