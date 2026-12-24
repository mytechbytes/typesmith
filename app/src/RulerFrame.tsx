import { useEffect, useLayoutEffect, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { CM, markerAt, markerSets, snap, type Axis, type Indents, type Margins, type Marker } from "./rulers";

interface Props {
  shown: boolean;
  /** The page the caret is on, counting from zero. */
  page: number;
  size: { width: number; height: number } | null;
  /** Screen pixels per point. */
  scale: number;
  /** Null when the page is set up by code. */
  margins: Margins | null;
  /** Null where paragraph indents do not apply. */
  indents: Indents | null;
  snapper: (axis: Axis, value: number) => number;
  set: (marker: Marker, centimetres: number) => void;
  /** Starts a new guide from a ruler. */
  pull: (axis: Axis, event: MouseEvent) => void;
  children: ReactNode;
}

const NAMES: Record<Marker, string> = {
  marginLeft: "Left margin",
  marginRight: "Right margin",
  marginTop: "Top margin",
  marginBottom: "Bottom margin",
  left: "Left indent",
  right: "Right indent",
  first: "First line indent",
};

const NONE: Indents = { left: 0, right: 0, first: 0 };

export function RulerFrame({ shown, page, size, scale, margins, indents, snapper, set, pull, children }: Props) {
  const root = useRef<HTMLDivElement>(null);
  /** Where the page's corner is, from the rulers' own. */
  const [origin, setOrigin] = useState({ x: 0, y: 0 });
  const [drag, setDrag] = useState<{ marker: Marker; at: number } | null>(null);
  const [moved, setMoved] = useState(0);

  useEffect(() => {
    const element = root.current!;
    const again = () => setMoved((n) => n + 1);
    element.addEventListener("scroll", again, true);
    const watch = new ResizeObserver(again);
    watch.observe(element);
    return () => {
      element.removeEventListener("scroll", again, true);
      watch.disconnect();
    };
  }, []);

  useLayoutEffect(() => {
    const sheet = root.current!.querySelectorAll(".design .page")[page];
    if (!sheet) return;
    const box = sheet.getBoundingClientRect();
    const own = root.current!.getBoundingClientRect();
    const next = { x: box.left - own.left, y: box.top - own.top };
    setOrigin((now) => (now.x === next.x && now.y === next.y ? now : next));
  }, [page, scale, size?.width, size?.height, shown, moved, children]);

  const start = (marker: Marker, event: MouseEvent) => {
    if (!size || !margins) return;
    event.preventDefault();
    event.stopPropagation();
    const axis: Axis = marker === "marginTop" || marker === "marginBottom" ? "y" : "x";
    const length = axis === "x" ? size.width : size.height;
    const from = axis === "x" ? event.clientX : event.clientY;
    const was = markerAt(marker, size, margins, indents ?? NONE);
    const where = (e: globalThis.MouseEvent) => {
      const to = was + ((axis === "x" ? e.clientX : e.clientY) - from) / scale;
      return Math.min(length, Math.max(0, snapper(axis, to)));
    };
    const follow = (e: globalThis.MouseEvent) => setDrag({ marker, at: where(e) });
    const finish = (e: globalThis.MouseEvent) => {
      window.removeEventListener("mousemove", follow);
      window.removeEventListener("mouseup", finish);
      setDrag(null);
      const at = where(e);
      if (Math.abs(at - was) >= 1) set(marker, markerSets(marker, at, size, margins, indents ?? NONE));
    };
    window.addEventListener("mousemove", follow);
    window.addEventListener("mouseup", finish);
  };

  const ruler = (axis: Axis) => {
    if (!size) return null;
    const length = axis === "x" ? size.width : size.height;
    // The rulers begin where the pages do, past the corner square.
    const at = (points: number) => origin[axis] - 20 + points * scale;
    const along = (value: number) => (axis === "x" ? { left: value } : { top: value });
    const extent = (value: number) => (axis === "x" ? { width: value } : { height: value });
    const markers: Marker[] = !margins
      ? []
      : axis === "y"
        ? ["marginTop", "marginBottom"]
        : ["marginLeft", "marginRight", ...(indents ? (["left", "first", "right"] as const) : [])];
    return (
      <div className={`ruler ${axis}`} onMouseDown={(event) => pull(axis === "x" ? "y" : "x", event)} title="Drag onto the page for a guide">
        <span className="paper" style={{ ...along(at(0)), ...extent(length * scale) }} />
        {margins &&
          (axis === "x"
            ? [
                [0, margins.left],
                [length - margins.right, margins.right],
              ]
            : [
                [0, margins.top],
                [length - margins.bottom, margins.bottom],
              ]
          ).map(([from, wide], i) => <span key={i} className="margin" style={{ ...along(at(from)), ...extent(wide * scale) }} />)}
        {Array.from({ length: Math.floor(length / (CM / 2)) + 1 }, (_, half) => (
          <span key={half} className={half % 2 ? "tick half" : "tick"} style={along(at((half * CM) / 2))}>
            {half % 2 ? "" : half / 2}
          </span>
        ))}
        {markers.map((marker) => (
          <span
            key={marker}
            role="slider"
            aria-label={NAMES[marker]}
            aria-valuenow={markerSets(marker, markerAt(marker, size, margins!, indents ?? NONE), size, margins!, indents ?? NONE)}
            title={NAMES[marker]}
            className={`marker ${marker}`}
            style={along(at(drag?.marker === marker ? drag.at : markerAt(marker, size, margins!, indents ?? NONE)))}
            onMouseDown={(event) => start(marker, event)}
          />
        ))}
      </div>
    );
  };

  return (
    <div className={shown ? "ruled shown" : "ruled"} ref={root}>
      {shown && (
        <>
          <span className="corner">cm</span>
          {ruler("x")}
          {ruler("y")}
        </>
      )}
      {children}
    </div>
  );
}
