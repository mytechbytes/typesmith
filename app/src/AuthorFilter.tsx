/** Chooses whose comments and changes are shown; "" is everyone. */
export function AuthorFilter({ names, value, set }: { names: string[]; value: string; set: (name: string) => void }) {
  if (names.length < 2 && !value) return null;
  return (
    <label>
      Show from
      <select value={value} onChange={(e) => set(e.target.value)}>
        <option value="">Everyone</option>
        {names.map((name) => (
          <option key={name} value={name}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
}
