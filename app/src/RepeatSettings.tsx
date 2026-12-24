import { useEffect, useState } from "react";
import type { Group, TableState } from "./api";
import type { DataList } from "./data";
import { Choice } from "./fields";
import type { TableAction } from "./TableSettings";

interface Props {
  table: TableState;
  /** The lists in the document's data. */
  lists: DataList[];
  change: (change: TableAction) => void;
}

const NONE: Group = { by: "", head: true, foot: true };

/** Rows that repeat for each item of a list, in the inspector. */
export function RepeatSettings({ table, lists, change }: Props) {
  const [list, setList] = useState("");
  const [groups, setGroups] = useState<Group[]>([NONE, NONE]);
  const [empty, setEmpty] = useState("No items");
  const stored = JSON.stringify(table.repeat && { ...table.repeat, part: null });
  useEffect(() => {
    setList(table.repeat?.list ?? "");
    setGroups([table.repeat?.groups[0] ?? NONE, table.repeat?.groups[1] ?? NONE]);
    setEmpty(table.repeat?.empty ?? "No items");
  }, [stored]);

  const chosen = list || lists[0]?.path || "";
  const keys = lists.find((l) => l.path === chosen)?.keys ?? [];
  const alter = (level: number, patch: Partial<Group>) =>
    setGroups(groups.map((g, i) => (i === level ? { ...g, ...patch } : g)));
  const apply = () => {
    // The second level only counts under a first.
    const wanted = groups[0].by ? groups.filter((g) => g.by) : [];
    change({ op: "rows", list: chosen, groups: wanted, empty, file: "" });
  };

  return (
    <>
      <strong>Repeating rows</strong>
      {!chosen ? (
        <p className="hint">Add a list, such as "items": [ … ], to the data to repeat this row for each item.</p>
      ) : (
        <>
          <Choice
            label="For each of"
            value={chosen}
            options={[...new Set([chosen, ...lists.map((l) => l.path)])].map((p): [string, string] => [p, p])}
            pick={setList}
          />
          {[0, 1].map((level) => {
            if (level === 1 && !groups[0].by) return null;
            const group = groups[level];
            const names = [...new Set([group.by, ...keys])].filter(Boolean);
            return (
              <div key={level}>
                <Choice
                  label={level ? "Then by" : "Group by"}
                  value={group.by}
                  options={[["", "Nothing"], ...names.map((k): [string, string] => [k, k])]}
                  pick={(by) => alter(level, { by })}
                />
                {group.by && (
                  <div className="buttons">
                    <button aria-pressed={group.head} onClick={() => alter(level, { head: !group.head })}>
                      Heading row
                    </button>
                    <button aria-pressed={group.foot} onClick={() => alter(level, { foot: !group.foot })}>
                      Subtotal row
                    </button>
                  </div>
                )}
              </div>
            );
          })}
          <label>
            If empty
            <input value={empty} onChange={(e) => setEmpty(e.target.value)} />
          </label>
          <div className="buttons">
            <button onClick={apply}>{table.repeat ? "Update rows" : "Repeat this row"}</button>
            {table.repeat && (
              <button onClick={() => change({ op: "rows", list: null, groups: [], empty: "", file: "" })}>
                Stop repeating
              </button>
            )}
          </div>
        </>
      )}
    </>
  );
}
