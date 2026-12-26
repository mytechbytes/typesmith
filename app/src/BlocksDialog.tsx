import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState, type FormEvent } from "react";

interface Block {
  name: string;
  text: string;
}

interface Props {
  insert: (name: string) => void;
  /** After a change to the library, which open documents may use. */
  changed: () => void;
  close: () => void;
}

/** Studio's library of shared blocks. */
export function BlocksDialog({ insert, changed, close }: Props) {
  const [blocks, setBlocks] = useState<Block[]>([]);
  const [name, setName] = useState("");
  const [text, setText] = useState("");
  const [problem, setProblem] = useState("");
  const saved = blocks.find((b) => b.name === name);

  useEffect(() => {
    void invoke<Block[]>("block_list").then(setBlocks, (e) => setProblem(String(e)));
  }, []);
  const choose = (block?: Block) => {
    setName(block?.name ?? "");
    setText(block?.text ?? "");
    setProblem("");
  };
  const change = async (command: string, args: Record<string, unknown>) => {
    try {
      setBlocks(await invoke<Block[]>(command, args));
      setProblem("");
      changed();
      return true;
    } catch (error) {
      setProblem(String(error));
      return false;
    }
  };
  const save = (event: FormEvent) => {
    event.preventDefault();
    void change("block_save", { name, text });
  };

  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <form className="dialog" role="dialog" aria-label="Shared blocks" onSubmit={save}>
        <h2>Shared blocks</h2>
        <label>
          Block
          <select value={saved?.name ?? ""} onChange={(e) => choose(blocks.find((b) => b.name === e.target.value))}>
            <option value="">New block</option>
            {blocks.map((b) => (
              <option key={b.name}>{b.name}</option>
            ))}
          </select>
        </label>
        <label>
          Name
          <input required value={name} placeholder="company-footer" onChange={(e) => setName(e.target.value)} />
        </label>
        <label>
          Typst
          <textarea rows={10} spellCheck={false} value={text} onChange={(e) => setText(e.target.value)} />
        </label>
        <p className="hint">
          A report gets its own copy, brought up to date when it is opened, exported or published. A published version
          never changes.
        </p>
        {problem && <p role="alert">{problem}</p>}
        <div className="buttons">
          <button type="button" onClick={close}>
            Close
          </button>
          {saved && (
            <button type="button" onClick={() => void change("block_delete", { name }).then((ok) => ok && choose())}>
              Delete
            </button>
          )}
          <button type="submit">Save</button>
          <button
            type="button"
            disabled={!name}
            onClick={async () => {
              if (await change("block_save", { name, text })) {
                insert(name);
                close();
              }
            }}
          >
            Insert
          </button>
        </div>
      </form>
    </div>
  );
}
