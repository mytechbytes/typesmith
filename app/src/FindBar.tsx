import { ChevronDown, ChevronUp, X } from "lucide-react";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Query } from "./api";

export interface Match {
  from: number;
  to: number;
}

/** The match to go to from a selection, wrapping at the ends of the document. */
export function following(matches: Match[], selection: Match, step: 1 | -1): Match | undefined {
  if (step === 1) return matches.find((m) => m.from >= selection.to) ?? matches[0];
  return matches.findLast((m) => m.to <= selection.from) ?? matches[matches.length - 1];
}

/** Words to search for are taken as typed. */
const exact = { autoCorrect: "off", autoCapitalize: "off", spellCheck: false } as const;

interface Props {
  id: number;
  text: string;
  selection: Match;
  pages: number;
  show: (match: Match) => void;
  replace: (query: Query, withText: string, only: number | null) => Promise<{ count: number; skipped: number }>;
  goToPage: (page: number) => void;
  close: () => void;
}

export function FindBar({ id, text, selection, pages, show, replace, goToPage, close }: Props) {
  const [query, setQuery] = useState<Query>({ text: "", matchCase: false, wholeWord: false, regex: false });
  const [withText, setWithText] = useState("");
  const [matches, setMatches] = useState<Match[]>([]);
  const [message, setMessage] = useState("");

  useEffect(() => {
    let latest = true;
    invoke<[number, number][]>("find_text", { id, query })
      .then((found) => {
        if (!latest) return;
        setMatches(found.map(([from, to]) => ({ from, to })));
      })
      .catch((error) => {
        if (!latest) return;
        setMatches([]);
        setMessage(String(error));
      });
    return () => {
      latest = false;
    };
  }, [id, text, query]);

  const index = matches.findIndex((m) => m.from === selection.from && m.to === selection.to);
  const go = (step: 1 | -1) => {
    const next = following(matches, selection, step);
    if (next) show(next);
  };
  const swap = async (only: number | null) => {
    const done = await replace(query, withText, only);
    const skipped = done.skipped ? `, ${done.skipped} left because they cross code` : "";
    setMessage(`Replaced ${done.count}${skipped}`);
  };
  const option = (key: "matchCase" | "wholeWord" | "regex", label: string) => (
    <label>
      <input type="checkbox" checked={query[key]} onChange={(e) => setQuery({ ...query, [key]: e.target.checked })} />
      {label}
    </label>
  );
  const status = message || (query.text ? (index >= 0 ? `${index + 1} of ${matches.length}` : `${matches.length} found`) : "");

  return (
    <div className="find-bar" role="search" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <input
        autoFocus
        {...exact}
        aria-label="Find"
        placeholder="Find"
        value={query.text}
        onChange={(e) => {
          setMessage("");
          setQuery({ ...query, text: e.target.value });
        }}
        onKeyDown={(e) => e.key === "Enter" && go(e.shiftKey ? -1 : 1)}
      />
      <button aria-label="Previous match" title="Previous match" disabled={!matches.length} onClick={() => go(-1)}>
        <ChevronUp size={15} />
      </button>
      <button aria-label="Next match" title="Next match" disabled={!matches.length} onClick={() => go(1)}>
        <ChevronDown size={15} />
      </button>
      <input {...exact} aria-label="Replace with" placeholder="Replace with" value={withText} onChange={(e) => setWithText(e.target.value)} />
      <button disabled={!matches.length} onClick={() => (index >= 0 ? void swap(selection.from) : go(1))}>
        Replace
      </button>
      <button disabled={!matches.length} onClick={() => void swap(null)}>
        Replace All
      </button>
      {option("matchCase", "Match case")}
      {option("wholeWord", "Whole word")}
      {option("regex", "Regex")}
      <span aria-live="polite">{status}</span>
      <label>
        Page
        <input
          type="number"
          min="1"
          max={pages}
          aria-label="Go to page"
          onKeyDown={(e) => e.key === "Enter" && goToPage(Number(e.currentTarget.value))}
        />
      </label>
      <button aria-label="Close find" title="Close" onClick={close}>
        <X size={14} />
      </button>
    </div>
  );
}
