import type { ReactNode } from "react";
import { inUnit, splitLength } from "./pictures";

/** An input that reports its value when it is left or Return is pressed. */
export function Field({ label, value, commit, type = "text", unit }: {
  label: string;
  value: string;
  commit: (value: string) => void;
  type?: "text" | "number";
  unit?: ReactNode;
}) {
  const done = (input: HTMLInputElement) => input.value !== value && commit(input.value.trim());
  return (
    <label>
      {label}
      <input
        // Another selection shows its own value.
        key={value}
        type={type}
        min={type === "number" ? "0" : undefined}
        step={type === "number" ? "any" : undefined}
        defaultValue={value}
        onBlur={(e) => done(e.currentTarget)}
        onKeyDown={(e) => e.key === "Enter" && done(e.currentTarget)}
      />
      {unit}
    </label>
  );
}

export function Choice({ label, value, options, pick }: {
  label: string;
  value: string;
  options: [string, string][];
  pick: (value: string) => void;
}) {
  return (
    <label>
      {label}
      <select aria-label={label} value={value} onChange={(e) => pick(e.target.value)}>
        {options.map(([option, name]) => (
          <option key={option} value={option}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
}

const UNITS: [string, string][] = [["", "Auto"], ["cm", "cm"], ["mm", "mm"], ["in", "in"], ["pt", "pt"], ["%", "%"]];

/** A size with its unit. Changing the unit keeps the size on the page. */
export function Size({ label, value, shown, set }: {
  label: string;
  value: string | null;
  /** The size on the page, in points. */
  shown: number;
  set: (value: string | null) => void;
}) {
  const [number, unit] = splitLength(value);
  return (
    <Field
      label={label}
      type="number"
      value={number}
      commit={(next) => set(Number(next) > 0 ? `${next}${unit || "cm"}` : null)}
      unit={
        <select aria-label={`${label} unit`} value={unit} onChange={(e) => set(e.target.value ? inUnit(shown, e.target.value) : null)}>
          {UNITS.map(([option, name]) => (
            <option key={option} value={option}>
              {name}
            </option>
          ))}
        </select>
      }
    />
  );
}

export const points = (value: string | null) => splitLength(value)[0];
export const written = (value: string) => (value === "" || !(Number(value) >= 0) ? null : `${value}pt`);

/** A colour well that reports only the colour finally chosen. */
export function Colour({ value, pick }: { value: string; pick: (colour: string) => void }) {
  return (
    <input
      key={value}
      type="color"
      className="colour"
      defaultValue={value}
      onBlur={(e) => e.target.value !== value && pick(e.target.value)}
      ref={(input) => {
        // React's onChange fires on every movement inside the picker.
        if (input) input.onchange = () => pick(input.value);
      }}
    />
  );
}
