import { expect, it } from "vitest";
import { lookup, parseData, rows } from "./data";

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
