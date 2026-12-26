import { expect, it } from "vitest";
import { packageRef, searchTemplates, withVersion } from "./templates";

const template = (name: string, description: string) => ({ name, description, version: "1.0.0", versions: ["1.0.0"], license: "MIT" });

it("finds templates by every word, names first", () => {
  const all = [template("letter", "An invoice letter"), template("tiny-invoice", "Bills"), template("thesis", "A thesis")];
  expect(searchTemplates(all, "Invoice").shown.map((t) => t.name)).toEqual(["tiny-invoice", "letter"]);
  expect(searchTemplates(all, "invoice letter").shown.map((t) => t.name)).toEqual(["letter"]);
  expect(searchTemplates(all, "", 2)).toMatchObject({ more: 1 });
});

it("reads and changes the version of the package a line imports", () => {
  const line = '#import "@preview/cetz:0.3.1": canvas';
  expect(packageRef(line)).toEqual({ name: "cetz", version: "0.3.1" });
  expect(withVersion(line, "0.4.0")).toBe('#import "@preview/cetz:0.4.0": canvas');
  expect(packageRef('#import "@local/mine:1.0.0"')).toBeNull();
});
