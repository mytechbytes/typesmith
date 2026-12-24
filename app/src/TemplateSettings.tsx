import { arranged, ownValue, settingLabel, type Setting, type Settings } from "./settings";

interface Props {
  found: Settings;
  /** `null` goes back to the template's own value. */
  change: (path: string[], value: string | null) => void;
}

/** A form for what the document's template can be told. */
export function TemplateSettings({ found, change }: Props) {
  const { set, others, source } = arranged(found.settings);

  const row = (setting: Setting, path: string[]) => {
    const label = settingLabel(setting.key);
    if (setting.kind === "group") {
      return (
        <fieldset key={setting.key}>
          <legend>{label}</legend>
          {setting.entries.map((entry) => row(entry, [...path, entry.key]))}
        </fieldset>
      );
    }
    // Entries of a group stay in the document even when empty.
    const top = path.length === 1;
    if (setting.kind === "bool") {
      return (
        <label key={setting.key} title={setting.help}>
          {label}
          <select
            aria-label={label}
            value={setting.value ?? ""}
            onChange={(e) => change(path, e.target.value || null)}
          >
            {top && <option value="">Template's own ({setting.default === "true" ? "yes" : "no"})</option>}
            <option value="true">Yes</option>
            <option value="false">No</option>
          </select>
        </label>
      );
    }
    const commit = (text: string) => {
      if (text === (setting.value ?? "")) return;
      change(path, text === "" && top ? null : text);
    };
    return (
      <label key={setting.key} title={setting.help}>
        {label}
        <input
          // A value changed elsewhere replaces what was typed.
          key={setting.value ?? ""}
          // An empty date box shows today in grey, as if it were set.
          type={setting.kind === "date" && setting.value !== null ? "date" : "text"}
          onFocus={(e) => setting.kind === "date" && (e.currentTarget.type = "date")}
          defaultValue={setting.value ?? ""}
          placeholder={ownValue(setting)}
          onBlur={(e) => {
            commit(e.currentTarget.value);
            if (setting.kind === "date" && e.currentTarget.value === "") e.currentTarget.type = "text";
          }}
          onKeyDown={(e) => e.key === "Enter" && commit(e.currentTarget.value)}
        />
      </label>
    );
  };

  return (
    <div className="template-settings">
      <strong>Template: {found.name}</strong>
      {set.map((s) => row(s, [s.key]))}
      {others.length > 0 && (
        <details>
          <summary>{others.length} more settings</summary>
          {others.map((s) => row(s, [s.key]))}
        </details>
      )}
      {source.length > 0 && <p className="hint">In Source view: {source.map((s) => settingLabel(s.key).toLowerCase()).join(", ")}.</p>}
      <hr />
    </div>
  );
}
