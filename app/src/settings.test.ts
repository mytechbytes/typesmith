import { expect, it } from "vitest";
import { arranged, ownValue, settingLabel, type Setting } from "./settings";

const setting = (key: string, patch: Partial<Setting> = {}): Setting => ({
  key,
  kind: "text",
  value: null,
  default: "none",
  help: "",
  entries: [],
  ...patch,
});

it("puts what the document sets first and what needs code last", () => {
  const found = arranged([
    setting("order-nr"),
    setting("theme", { kind: "code", value: "theme.bold" }),
    setting("invoice-nr", { value: "1" }),
    setting("payee", { kind: "group", value: "" }),
  ]);
  expect(found.set.map((s) => s.key)).toEqual(["invoice-nr"]);
  expect(found.others.map((s) => s.key)).toEqual(["order-nr"]);
  expect(found.source.map((s) => s.key)).toEqual(["theme", "payee"]);
});

it("names a setting and shows the template's own value", () => {
  expect(settingLabel("tax-exempt-small_biz")).toBe("Tax exempt small biz");
  expect(ownValue(setting("a"))).toBe("Not set");
  expect(ownValue(setting("a", { default: '"de"' }))).toBe("de");
  expect(ownValue(setting("a", { default: "1" }))).toBe("1");
});
