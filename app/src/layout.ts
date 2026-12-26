/** Where the panels are. Kept apart from the components so it can be tested. */
export type PanelId = "structure" | "diagnostics" | "properties" | "data" | "code" | "references" | "sources" | "comments" | "changes" | "proof";
export type Dock = "left" | "right" | "float";

export interface Panel {
  visible: boolean;
  minimized: boolean;
  dock: Dock;
  /** Position and size while floating. */
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Layout {
  panels: Record<PanelId, Panel>;
  left: number;
  right: number;
}

export const titles: Record<PanelId, string> = {
  structure: "Document Structure",
  diagnostics: "Diagnostics",
  properties: "Properties",
  data: "Data",
  code: "Code",
  references: "References",
  sources: "Sources",
  comments: "Comments",
  changes: "Changes",
  proof: "Check",
};

const floating = { minimized: false, x: 160, y: 180, width: 280, height: 260 };

export const defaultLayout: Layout = {
  left: 240,
  right: 230,
  panels: {
    structure: { ...floating, visible: true, dock: "left" },
    diagnostics: { ...floating, visible: false, dock: "left" },
    properties: { ...floating, visible: true, dock: "right" },
    data: { ...floating, visible: false, dock: "left" },
    code: { ...floating, visible: false, dock: "left" },
    references: { ...floating, visible: false, dock: "left" },
    sources: { ...floating, visible: false, dock: "left" },
    comments: { ...floating, visible: false, dock: "left" },
    changes: { ...floating, visible: false, dock: "left" },
    proof: { ...floating, visible: false, dock: "left" },
  },
};

/** Applies a change. A side holds one window at a time, so the window it lands on replaces what was there. */
export function change(layout: Layout, id: PanelId, patch: Partial<Panel>): Layout {
  const next = { ...layout.panels[id], ...patch };
  const panels = { ...layout.panels, [id]: next };
  if (next.visible && next.dock !== "float") {
    for (const other of Object.keys(panels) as PanelId[]) {
      if (other !== id && panels[other].visible && panels[other].dock === next.dock) {
        panels[other] = { ...panels[other], visible: false };
      }
    }
  }
  return { ...layout, panels };
}

export const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));

/** Reads a stored layout, keeping the default for anything missing or invalid. */
export function parseLayout(stored: string | null): Layout {
  let saved: Partial<Layout> | null = null;
  try {
    saved = stored ? JSON.parse(stored) : null;
  } catch {
    saved = null;
  }
  const number = (value: unknown, fallback: number) =>
    typeof value === "number" && Number.isFinite(value) ? value : fallback;
  const panel = (id: PanelId): Panel => {
    const base = defaultLayout.panels[id];
    const found: Partial<Panel> = saved?.panels?.[id] ?? {};
    return {
      visible: typeof found.visible === "boolean" ? found.visible : base.visible,
      minimized: typeof found.minimized === "boolean" ? found.minimized : base.minimized,
      dock: ["left", "right", "float"].includes(found.dock!) ? found.dock! : base.dock,
      x: Math.max(0, number(found.x, base.x)),
      y: Math.max(0, number(found.y, base.y)),
      width: clamp(number(found.width, base.width), 180, 800),
      height: clamp(number(found.height, base.height), 120, 800),
    };
  };
  return onePerSide({
    left: clamp(number(saved?.left, defaultLayout.left), 160, 480),
    right: clamp(number(saved?.right, defaultLayout.right), 160, 480),
    panels: {
      structure: panel("structure"),
      diagnostics: panel("diagnostics"),
      properties: panel("properties"),
      data: panel("data"),
      code: panel("code"),
      references: panel("references"),
      sources: panel("sources"),
      comments: panel("comments"),
      changes: panel("changes"),
      proof: panel("proof"),
    },
  });
}

/** A layout stored by an earlier version may have several windows on a side; the first stays. */
function onePerSide(layout: Layout): Layout {
  const taken = new Set<Dock>();
  const panels = { ...layout.panels };
  for (const id of Object.keys(panels) as PanelId[]) {
    const { visible, dock } = panels[id];
    if (!visible || dock === "float") continue;
    if (taken.has(dock)) panels[id] = { ...panels[id], visible: false };
    else taken.add(dock);
  }
  return { ...layout, panels };
}
