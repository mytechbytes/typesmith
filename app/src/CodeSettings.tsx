import { useState } from "react";
import type { Code, PlacedCode } from "./api";
import { codeContent, codeValue } from "./data";
import { Choice, Field } from "./fields";

interface Props {
  found: PlacedCode;
  change: (code: Code) => void;
  remove: () => void;
}

/** What a QR code or barcode holds, and its size. */
export function CodeSettings({ found, change, remove }: Props) {
  const code = found.code;
  const content = codeContent(code.value);
  const [formula, setFormula] = useState(content.formula);
  const set = (patch: Partial<Code>) => change({ ...code, ...patch });
  const size = (key: "width" | "height", text: string) => {
    const value = Number(text);
    if (!(value >= 0.5 && value <= 25)) return;
    set(code.kind === "qr" ? { width: value, height: value } : { [key]: value });
  };
  return (
    <>
      <strong>{code.kind === "qr" ? "QR code" : "Barcode"}</strong>
      <Choice
        label="Type"
        value={code.kind}
        options={[["qr", "QR code"], ["code128", "Code 128"]]}
        pick={(kind) =>
          set(kind === "qr" ? { kind: "qr", height: code.width } : { kind: "code128", height: Math.max(0.5, code.width / 3) })
        }
      />
      <Choice
        label="Holds"
        value={formula ? "formula" : "text"}
        options={[["text", "Fixed text"], ["formula", "Field or formula"]]}
        pick={(mode) => setFormula(mode === "formula")}
      />
      <Field
        key={formula ? "formula" : "text"}
        label={formula ? "Formula" : "Text"}
        value={formula === content.formula ? content.text : ""}
        commit={(text) => {
          if (text) set({ value: codeValue(text, formula) });
        }}
      />
      {code.kind === "code128" && <p className="hint">Code 128 takes up to 80 English letters, digits and signs.</p>}
      {code.kind === "qr" ? (
        <Field label="Size" type="number" unit="cm" value={String(code.width)} commit={(v) => size("width", v)} />
      ) : (
        <>
          <Field label="Width" type="number" unit="cm" value={String(code.width)} commit={(v) => size("width", v)} />
          <Field label="Height" type="number" unit="cm" value={String(code.height)} commit={(v) => size("height", v)} />
        </>
      )}
      <button onClick={remove}>Remove</button>
    </>
  );
}
