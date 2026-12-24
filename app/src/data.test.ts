import { expect, it } from "vitest";
import { lookup, missingValues, parseData, rows } from "./data";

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
