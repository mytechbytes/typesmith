interface Props {
  title: string;
  inline: boolean;
  align: string | null;
  /** The size as written, if it can be shown in one word. */
  size?: string;
  /** Returns it to its natural size, where it has one. */
  reset?: (() => void) | null;
  place: (patch: { inline?: boolean; align: string | null }) => void;
  remove: () => void;
}

export function PictureBar({ title, inline, align, size, reset, place, remove }: Props) {
  return (
    <div className="find-bar header-bar" data-keeps-focus>
      <strong>{title}</strong>
      <label>
        <input type="checkbox" checked={inline} onChange={(e) => place({ inline: e.target.checked, align: null })} />
        In a line of text
      </label>
      {!inline &&
        (["left", "center", "right"] as const).map((side) => (
          <button key={side} aria-pressed={align === side} onClick={() => place({ align: side })}>
            {side === "left" ? "Left" : side === "center" ? "Centre" : "Right"}
          </button>
        ))}
      {size && <span>{size}</span>}
      {reset !== undefined && (
        <button disabled={reset === null} onClick={() => reset?.()}>
          Reset size
        </button>
      )}
      <button onClick={remove}>Remove</button>
    </div>
  );
}
