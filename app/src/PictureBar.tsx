import type { Picture } from "./api";

interface Props {
  picture: Picture;
  change: (picture: Picture) => void;
  remove: () => void;
}

export function PictureBar({ picture, change, remove }: Props) {
  return (
    <div className="find-bar header-bar" data-keeps-focus>
      <strong>Picture</strong>
      <label>
        <input
          type="checkbox"
          checked={picture.inline}
          onChange={(e) => change({ ...picture, inline: e.target.checked, align: null })}
        />
        In a line of text
      </label>
      {!picture.inline &&
        (["left", "center", "right"] as const).map((align) => (
          <button key={align} aria-pressed={picture.align === align} onClick={() => change({ ...picture, align })}>
            {align === "left" ? "Left" : align === "center" ? "Centre" : "Right"}
          </button>
        ))}
      <span>{picture.width ?? "Natural size"}</span>
      <button disabled={picture.width === null && picture.height === null} onClick={() => change({ ...picture, width: null, height: null })}>
        Reset size
      </button>
      <button onClick={remove}>Remove</button>
    </div>
  );
}
