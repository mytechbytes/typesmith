import type { Inline } from "./api";
import { Colour, Field } from "./fields";

const names = {
  link: "Link", badge: "Badge", checkbox: "Checkbox", radio: "Radio button",
  progress: "Progress bar", status: "Status dot", rating: "Rating",
};

interface Props {
  item: Inline;
  change: (item: Inline) => void;
  remove: (keep: boolean) => void;
}

const whole = (value: string, max: number) => Math.min(max, Math.max(0, Math.round(Number(value) || 0)));

export function InlineSettings({ item, change, remove }: Props) {
  const set = (patch: Partial<Inline>) => change({ ...item, ...patch });
  const kind = item.kind;
  return (
    <>
      <strong>{names[kind]}</strong>
      {kind === "link" && <Field label="Address" value={item.url ?? ""} commit={(url) => url && set({ url })} />}
      {(kind === "checkbox" || kind === "radio") && (
        <label>
          <input type="checkbox" checked={item.checked} onChange={(e) => set({ checked: e.target.checked })} />
          {kind === "checkbox" ? "Ticked" : "Chosen"}
        </label>
      )}
      {kind === "progress" && (
        <>
          <Field label="Done" type="number" unit="%" value={String(item.value)} commit={(v) => set({ value: whole(v, 100) })} />
          <Field label="Width" value={item.width ?? ""} commit={(width) => width && set({ width })} />
          <p className="hint">A length such as 4cm or 50%.</p>
        </>
      )}
      {kind === "rating" && (
        <>
          <Field label="Stars given" type="number" value={String(item.value)} commit={(v) => set({ value: whole(v, item.max) })} />
          <Field
            label="Out of"
            type="number"
            value={String(item.max)}
            commit={(v) => {
              const max = Math.max(1, whole(v, 10));
              set({ max, value: Math.min(item.value, max) });
            }}
          />
        </>
      )}
      {["badge", "progress", "status", "rating"].includes(kind) && (
        <label>
          Colour
          <Colour value={item.colour ?? "#000000"} pick={(colour) => set({ colour })} />
        </label>
      )}
      <div className="row">
        <button type="button" onClick={() => remove(false)}>
          Remove
        </button>
        {(kind === "link" || kind === "badge") && (
          <button type="button" onClick={() => remove(true)}>
            Remove, keep text
          </button>
        )}
      </div>
    </>
  );
}
