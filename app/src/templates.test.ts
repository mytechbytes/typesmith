import { expect, it } from "vitest";
import { searchTemplates } from "./templates";

const template = (name: string, description: string) => ({ name, description, version: "1.0.0", license: "MIT" });

it("finds templates by every word, names first", () => {
  const all = [template("letter", "An invoice letter"), template("tiny-invoice", "Bills"), template("thesis", "A thesis")];
  expect(searchTemplates(all, "Invoice").shown.map((t) => t.name)).toEqual(["tiny-invoice", "letter"]);
  expect(searchTemplates(all, "invoice letter").shown.map((t) => t.name)).toEqual(["letter"]);
  expect(searchTemplates(all, "", 2)).toMatchObject({ more: 1 });
});
