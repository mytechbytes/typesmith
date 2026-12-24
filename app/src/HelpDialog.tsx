import { GUIDE, shortcuts } from "./help";

export function HelpDialog({ close }: { close: () => void }) {
  const modifier = navigator.platform.startsWith("Mac") ? "⌘" : "Ctrl";
  return (
    <div className="overlay" data-keeps-focus onKeyDown={(e) => e.key === "Escape" && close()}>
      <div className="dialog help" role="dialog" aria-label="Getting Started">
        <h2>Getting Started</h2>
        {GUIDE.map((section) => (
          <section key={section.title}>
            <h3>{section.title}</h3>
            <ul>
              {section.points.map((point) => (
                <li key={point}>{point}</li>
              ))}
            </ul>
          </section>
        ))}
        <h3>Keyboard shortcuts</h3>
        <dl>
          {shortcuts().map(([name, keys]) => (
            <div key={name}>
              <dt>{name}</dt>
              <dd>{keys.replace("Mod", modifier)}</dd>
            </div>
          ))}
        </dl>
        <div className="buttons">
          <button type="button" autoFocus onClick={close}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
