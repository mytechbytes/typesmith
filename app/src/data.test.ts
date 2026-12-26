import { expect, it } from "vitest";
import { comparison, conditionFields, inRow, lists, lookup, missingValues, parseData, rows, codeContent, codeValue } from "./data";

const data = { customer: { name: "Asha" }, items: [{ price: 10 }], paid: false, "a.b": 1 };

it("lists every value with the path a field would use", () => {
  const found = rows(data).map((r) => [r.path, r.depth, r.value]);
  expect(found).toEqual([
    ["customer", 0, null],
    ["customer.name", 1, "Asha"],
    ["items", 0, null],
    ["items.0", 1, null],
    ["items.0.price", 2, "10"],
    ["paid", 0, "No"],
  ]);
});

it("finds values by path and reports what is missing", () => {
  expect(lookup(data, "items.0.price")).toBe(10);
  expect(lookup(data, "customer.city")).toBeUndefined();
  expect(lookup(data, "constructor")).toBeUndefined();
  expect(parseData("{").error).not.toBeNull();
});

it("counts a parameter with a default as supplied", () => {
  const parameters = [
    { name: "heading", default: "Sales" },
    { name: "from", default: "" },
  ];
  expect(missingValues(data, ["heading", "from", "total", "total", "paid"], parameters)).toEqual(["from", "total"]);
});

it("finds the lists to repeat over and names an item of one within its row", () => {
  expect(lists({ order: { lines: [{ qty: 1 }, { note: "x" }] }, tags: ["a"] })).toEqual([
    { path: "order.lines", keys: ["qty", "note"], numbers: ["qty"] },
    { path: "tags", keys: [] },
  ]);
  expect(inRow("order.lines.0.qty", "order.lines")).toBe("item.qty");
  expect(inRow("total", "order.lines")).toBe("total");
  expect(missingValues(data, ["items"], [])).toEqual([]);
});

it("writes a condition from a field, a comparison and a value", () => {
  expect(comparison("status", "=", "paid")).toBe('status = "paid"');
  expect(comparison("total", ">", " 1000 ")).toBe("total > 1000");
  expect(comparison("paid", "=", "No")).toBe("paid = false");
  expect(comparison("note", "empty", "")).toBe('default(note, "") = ""');
  expect(comparison("size", "=", '6" pipe')).toBe("size = '6\" pipe'");
  expect(conditionFields({ total: 1, lines: [{ qty: 2 }] }, ["rate"], "lines")).toEqual(["item.qty", "index", "total", "rate"]);
});

it("fixed text in a code is kept apart from a formula", () => {
  for (const text of ['say "hi" \\ bye', "https://example.com"]) {
    expect(codeContent(codeValue(text, false))).toEqual({ text, formula: false });
  }
  expect(codeContent('"a" + b + "c"')).toEqual({ text: '"a" + b + "c"', formula: true });
});
