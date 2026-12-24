import { DIALECTS, findingKey, type Finding, type Fix, type Report } from "./proofing";

interface Props {
  report: Report | null;
  dialect: string;
  setDialect: (dialect: string) => void;
  dictionary: string[];
  setDictionary: (words: string[]) => void;
  ignored: Set<string>;
  ignore: (key: string) => void;
  go: (found: Finding) => void;
  apply: (fix: Fix) => void;
}

export function ProofPanel({ report, dialect, setDialect, dictionary, setDictionary, ignored, ignore, go, apply }: Props) {
  const shown = (found: Finding[]) => found.filter((f) => !ignored.has(findingKey(f)));
  const list = (found: Finding[], none: string) =>
    found.length === 0 ? (
      <p className="hint">{none}</p>
    ) : (
      found.map((item) => (
        <section key={`${item.from} ${item.to} ${item.message}`} className="comment">
          <button className="code-title" onClick={() => go(item)} title="Go to this place">
            <span className="comment-text">{item.words}</span>
          </button>
          <small>
            {item.kind}: {item.message}
          </small>
          <div className="code-buttons">
            {item.fixes.map((fix) => (
              <button key={fix.label} onClick={() => apply(fix)}>
                {fix.label}
              </button>
            ))}
            <button onClick={() => ignore(findingKey(item))}>Ignore</button>
            {item.spelling && (
              <button onClick={() => setDictionary([...dictionary, item.words.toLowerCase()])}>Add to dictionary</button>
            )}
          </div>
        </section>
      ))
    );

  return (
    <div className="code-panel" data-keeps-focus>
      <label>
        Language
        <select value={dialect} onChange={(e) => setDialect(e.target.value)}>
          {DIALECTS.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <h3>Spelling and grammar</h3>
      {report ? list(shown(report.language), "Nothing to correct.") : <p className="hint">Checking…</p>}
      <h3>Accessibility</h3>
      {report && list(shown(report.accessibility), "Nothing found.")}
      {dictionary.length > 0 && (
        <>
          <h3>Your dictionary</h3>
          <div className="code-buttons">
            {dictionary.map((word) => (
              <button key={word} title="Remove from dictionary" onClick={() => setDictionary(dictionary.filter((w) => w !== word))}>
                {word} ×
              </button>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
