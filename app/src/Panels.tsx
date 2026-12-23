import { ChevronDown, ChevronRight, PanelLeft, PanelRight, PictureInPicture2, X } from "lucide-react";
import { type PointerEvent, type ReactNode } from "react";
import { change, clamp, titles, type Dock, type Layout, type PanelId } from "./layout";

interface Props {
  layout: Layout;
  setLayout: (next: (layout: Layout) => Layout) => void;
  content: Record<PanelId, ReactNode>;
}

/** Calls `move` with the distance dragged until the button is released. */
function drag(event: PointerEvent, move: (dx: number, dy: number) => void) {
  event.preventDefault();
  const { clientX, clientY } = event;
  const follow = (next: globalThis.PointerEvent) => move(next.clientX - clientX, next.clientY - clientY);
  const stop = () => {
    window.removeEventListener("pointermove", follow);
    window.removeEventListener("pointerup", stop);
  };
  window.addEventListener("pointermove", follow);
  window.addEventListener("pointerup", stop);
}

function Frame({ id, layout, setLayout, content }: Props & { id: PanelId }) {
  const panel = layout.panels[id];
  const set = (patch: Partial<typeof panel>) => setLayout((l) => change(l, id, patch));
  const floating = panel.dock === "float";

  const header = (event: PointerEvent<HTMLElement>) => {
    if ((event.target as HTMLElement).closest("button")) return;
    const box = event.currentTarget.parentElement!.getBoundingClientRect();
    const start = floating ? panel : { x: box.left, y: box.top };
    drag(event, (dx, dy) => {
      // A short drag is a click, not an undocking.
      if (!floating && Math.abs(dx) + Math.abs(dy) < 8) return;
      set({
        dock: "float",
        x: clamp(start.x + dx, 0, window.innerWidth - 60),
        y: clamp(start.y + dy, 0, window.innerHeight - 40),
      });
    });
  };

  const button = (label: string, dock: Dock, icon: ReactNode) => (
    <button title={label} aria-label={`${label} ${titles[id]}`} aria-pressed={panel.dock === dock} onClick={() => set({ dock })}>
      {icon}
    </button>
  );

  return (
    <section
      className={floating ? "panel floating" : "panel"}
      aria-label={titles[id]}
      style={floating ? { left: panel.x, top: panel.y, width: panel.width, height: panel.minimized ? undefined : panel.height } : undefined}
    >
      <header onPointerDown={header}>
        <button
          title={panel.minimized ? "Restore" : "Minimize"}
          aria-label={`${panel.minimized ? "Restore" : "Minimize"} ${titles[id]}`}
          onClick={() => set({ minimized: !panel.minimized })}
        >
          {panel.minimized ? <ChevronRight size={14} /> : <ChevronDown size={14} />}
        </button>
        <strong>{titles[id]}</strong>
        {button("Dock left", "left", <PanelLeft size={14} />)}
        {button("Float", "float", <PictureInPicture2 size={14} />)}
        {button("Dock right", "right", <PanelRight size={14} />)}
        <button title="Hide" aria-label={`Hide ${titles[id]}`} onClick={() => set({ visible: false })}>
          <X size={14} />
        </button>
      </header>
      {!panel.minimized && <div className="body">{content[id]}</div>}
      {floating && !panel.minimized && (
        <div
          className="grip"
          onPointerDown={(event) =>
            drag(event, (dx, dy) =>
              set({ width: clamp(panel.width + dx, 180, 800), height: clamp(panel.height + dy, 120, 800) }),
            )
          }
        />
      )}
    </section>
  );
}

function ids(layout: Layout, dock: Dock) {
  return (Object.keys(layout.panels) as PanelId[]).filter(
    (id) => layout.panels[id].visible && layout.panels[id].dock === dock,
  );
}

export function DockColumn(props: Props & { side: "left" | "right" }) {
  const { side, layout, setLayout } = props;
  const found = ids(layout, side);
  if (found.length === 0) return null;
  return (
    <div className={`dock ${side}`} style={{ width: layout[side] }}>
      {found.map((id) => (
        <Frame key={id} id={id} {...props} />
      ))}
      <div
        className="splitter"
        role="separator"
        aria-label={`Resize ${side} panels`}
        onPointerDown={(event) => {
          const width = layout[side];
          drag(event, (dx) =>
            setLayout((l) => ({ ...l, [side]: clamp(width + (side === "left" ? dx : -dx), 160, 480) })),
          );
        }}
      />
    </div>
  );
}

export function FloatingPanels(props: Props) {
  return ids(props.layout, "float").map((id) => <Frame key={id} id={id} {...props} />);
}
