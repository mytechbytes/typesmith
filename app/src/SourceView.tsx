import { defaultKeymap, indentWithTab } from "@codemirror/commands";
import { HighlightStyle, StreamLanguage, syntaxHighlighting } from "@codemirror/language";
import { lintGutter, setDiagnostics } from "@codemirror/lint";
import { openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { Annotation, Compartment, EditorState } from "@codemirror/state";
import { EditorView, drawSelection, highlightActiveLine, keymap, lineNumbers } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { useEffect, useRef } from "react";
import type { Diagnostic } from "./api";
import { atLine, fromEditor, toEditor } from "./offsets";

/** A light highlighter for comments, strings, code and headings. */
const typst = StreamLanguage.define<{ comment: boolean }>({
  startState: () => ({ comment: false }),
  token(stream, state) {
    if (state.comment || stream.match("/*")) {
      state.comment = !stream.skipTo("*/");
      if (state.comment) stream.skipToEnd();
      else stream.match("*/");
      return "comment";
    }
    if (stream.match("//")) {
      stream.skipToEnd();
      return "comment";
    }
    if (stream.sol() && stream.match(/^\s*=+\s.*/)) return "heading";
    if (stream.match(/^"(?:[^"\\]|\\.)*"/)) return "string";
    if (stream.match(/^#[\p{L}_][\p{L}\p{N}_-]*/u)) return "keyword";
    stream.next();
    return null;
  },
});

const highlight = HighlightStyle.define([
  { tag: tags.comment, color: "#7a8a99" },
  { tag: tags.string, color: "#2f9e62" },
  { tag: tags.keyword, color: "#3d7fe0" },
  { tag: tags.heading, fontWeight: "700" },
]);

/** Marks changes that come from the document rather than the keyboard. */
const external = Annotation.define<boolean>();

interface Props {
  id: number;
  text: string;
  /** Changes when the editor must take the document's text again. */
  revision: number;
  cursor: number;
  readOnly: boolean;
  diagnostics: Diagnostic[];
  /** Text is given with `\n` line endings. */
  onChange: (text: string) => void;
  onCursor: (offset: number) => void;
}

export function SourceView(props: Props) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView>(null);
  const latest = useRef(props);
  latest.current = props;
  /** The offset last reported, so that it is not applied back to the editor. */
  const reported = useRef(-1);
  const lock = useRef(new Compartment());

  // The menu's Find belongs to the editor while the source is shown.
  useEffect(() => {
    const find = () => view.current && openSearchPanel(view.current);
    window.addEventListener("typesmith:find", find);
    return () => window.removeEventListener("typesmith:find", find);
  }, []);

  useEffect(() => {
    const normalized = latest.current.text.replaceAll("\r\n", "\n");
    const editor = new EditorView({
      parent: host.current!,
      state: EditorState.create({
        doc: normalized,
        extensions: [
          EditorState.lineSeparator.of("\n"),
          lineNumbers(),
          lintGutter(),
          drawSelection(),
          highlightActiveLine(),
          EditorView.lineWrapping,
          search({ top: true }),
          typst,
          lock.current.of(EditorState.readOnly.of(latest.current.readOnly)),
          syntaxHighlighting(highlight),
          keymap.of([...searchKeymap, indentWithTab, ...defaultKeymap]),
          EditorView.contentAttributes.of({ "aria-label": "Typst source", spellcheck: "false" }),
          EditorView.updateListener.of((update) => {
            const typed = update.transactions.some((t) => t.docChanged && !t.annotation(external));
            const text = update.state.doc.toString();
            if (typed) latest.current.onChange(text);
            if (update.selectionSet || typed) {
              const stored = latest.current.text.includes("\r\n") ? text.replaceAll("\n", "\r\n") : text;
              reported.current = fromEditor(stored, update.state.selection.main.head);
              latest.current.onCursor(reported.current);
            }
          }),
        ],
      }),
    });
    view.current = editor;
    editor.focus();
    return () => editor.destroy();
  }, [props.id]);

  useEffect(() => {
    view.current!.dispatch({ effects: lock.current.reconfigure(EditorState.readOnly.of(props.readOnly)) });
  }, [props.readOnly]);

  useEffect(() => {
    const editor = view.current!;
    const next = props.text.replaceAll("\r\n", "\n");
    const now = editor.state.doc.toString();
    if (next === now) return;
    // Replace only the differing middle so the view does not jump.
    let start = 0;
    while (start < now.length && now[start] === next[start]) start++;
    let end = 0;
    while (end < now.length - start && end < next.length - start && now[now.length - 1 - end] === next[next.length - 1 - end]) end++;
    editor.dispatch({
      changes: { from: start, to: now.length - end, insert: next.slice(start, next.length - end) },
      annotations: external.of(true),
    });
  }, [props.revision]);

  useEffect(() => {
    const editor = view.current!;
    if (props.cursor === reported.current) return;
    const position = Math.min(toEditor(props.text, props.cursor), editor.state.doc.length);
    reported.current = props.cursor;
    editor.dispatch({ selection: { anchor: position }, scrollIntoView: true });
  }, [props.cursor, props.revision]);

  useEffect(() => {
    const editor = view.current!;
    const lines = editor.state.doc.toString().split("\n");
    const marks = props.diagnostics
      .filter((d) => d.file === null && d.line !== null)
      .map((d) => {
        const from = Math.min(atLine(lines, d.line!, d.column!), editor.state.doc.length);
        return {
          from,
          to: Math.min(from + 1, editor.state.doc.length),
          severity: d.error ? ("error" as const) : ("warning" as const),
          message: d.message,
        };
      })
      .sort((a, b) => a.from - b.from);
    editor.dispatch(setDiagnostics(editor.state, marks));
  }, [props.diagnostics, props.revision]);

  return <div className="source" ref={host} />;
}
