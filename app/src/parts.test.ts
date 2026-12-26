import { describe, expect, it } from "vitest";
import { chartCode, subreportCode } from "./parts";

describe("charts and subreports", () => {
  it("reads a list by name, so that one not there yet is empty", () => {
    expect(chartCode({ kind: "bar-chart", list: "a.sales", label: "name", value: 'to"tal', title: " " })).toBe(
      '#ts.bar-chart(json(dc-file).at("a", default: (:)).at("sales", default: ()), label: "name", value: "to\\"tal")',
    );
  });
  it("writes a block repeated for each parent", () => {
    const code = subreportCode({ parents: "customers", lines: "invoices", key: "id", match: "customer_id", heading: "name", columns: ["no"] });
    expect(code).toContain('match: "customer_id",');
    expect(code).toContain('..lines.map(row => ([#row.at("no", default: "")],)).flatten(),');
  });
});
