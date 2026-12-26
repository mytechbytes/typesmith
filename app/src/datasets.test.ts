import { describe, expect, it } from "vitest";
import { entry, fitted, unnamed, type Definition } from "./datasets";

const definition = (sql: string, path = ""): Definition => ({
  connection: "billing",
  params: [{ name: "since", type: "date", required: false, default: "" }],
  entries: [{ ...entry(), name: "a", sql, path, records: "data" }],
});

describe("datasets", () => {
  it("finds the parameters a query still needs", () => {
    const sql = "select ':no', total::text from t -- :never\nwhere no = :invoice_no and day > :since and c = :invoice.customer";
    expect(unnamed(definition(sql))).toEqual(["invoice_no"]);
    expect(unnamed(definition("", "invoices/{no}"))).toEqual(["no"]);
  });

  it("keeps only what a kind of connection uses", () => {
    const both = definition("select 1", "p");
    expect(fitted(both, "postgres").entries[0]).toMatchObject({ sql: "select 1", path: "", records: "" });
    expect(fitted(both, "rest").entries[0]).toMatchObject({ sql: "", path: "p", records: "data" });
    expect(fitted(both, "csv").entries[0]).toMatchObject({ sql: "", path: "", records: "data" });
    expect(fitted(both, undefined)).toBe(both);
  });
});

describe("a MongoDB pipeline", () => {
  it("names only the values it asks for", () => {
    const sql = '{"collection":"c","pipeline":[{"$match":{"no": :no,"day":{"$in":[ :day, :day]},"paid":true,"note":"a:b"}}]}';
    expect(unnamed({ connection: "m", params: [], entries: [{ ...entry(), sql }] })).toEqual(["no", "day"]);
  });
});
