import { ChevronDown, ChevronUp } from "lucide-react";
import { type ReactNode } from "react";
import { commands, ribbon } from "./commands";

const modifier = navigator.platform.startsWith("Mac") ? "⌘" : "Ctrl";

interface Props {
  collapsed: boolean;
  hasDocument: boolean;
  active: string[];
  run: (command: string) => void;
  /** Groups that hold more than buttons, by name. */
  custom: Record<string, ReactNode>;
  tab: string;
  setTab: (tab: string) => void;
  /** Sits at the end of the tab row. */
  search: ReactNode;
}

export function Ribbon({ collapsed, hasDocument, active, run, custom, tab, setTab, search }: Props) {
  return (
    <div className="ribbon">
      <nav role="tablist" aria-label="Ribbon">
        {Object.keys(ribbon).map((name) => (
          <button
            key={name}
            role="tab"
            aria-selected={tab === name}
            onClick={() => {
              setTab(name);
              if (collapsed) run("ribbon");
            }}
          >
            {name}
          </button>
        ))}
        {search}
        <button className="collapse" title={collapsed ? "Expand ribbon" : "Collapse ribbon"} aria-label="Collapse or expand ribbon" onClick={() => run("ribbon")}>
          {collapsed ? <ChevronDown size={16} /> : <ChevronUp size={16} />}
        </button>
      </nav>
      {!collapsed && (
        <div className="groups" role="tabpanel" aria-label={tab}>
          {ribbon[tab].map((group) => (
            <div className="group" key={group.name} data-group={group.name}>
              {custom[group.name]}
              <div className="tools">
                {group.items.map((id) => {
                  const command = commands[id];
                  const disabled = command.later !== undefined || (command.needsDocument && !hasDocument);
                  const keys = command.keys?.replace("Mod", modifier);
                  const note = command.later ? ` (arrives in Phase ${command.later})` : keys ? ` (${keys})` : "";
                  return (
                    <button
                      key={id}
                      disabled={disabled}
                      title={`${command.help}${note}`}
                      aria-pressed={active.includes(id) || undefined}
                      onClick={() => run(id)}
                    >
                      <command.icon size={16} />
                      <span>{command.label}</span>
                    </button>
                  );
                })}
              </div>
              <div className="caption">{group.name}</div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
