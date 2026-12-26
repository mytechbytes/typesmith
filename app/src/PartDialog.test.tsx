// @vitest-environment happy-dom
import { act, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { PartDialog } from "./PartDialog";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let unmount = () => {};
afterEach(() => {
  unmount();
  document.body.innerHTML = "";
});

function show(node: ReactNode) {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  act(() => root.render(node));
  unmount = () => act(() => root.unmount());
  return host.querySelector<HTMLButtonElement>('button[type="submit"]')!;
}

const lists = [
  { path: "customers", keys: ["id", "name", "total"] },
  { path: "invoices", keys: ["customer_id", "no", "amount"] },
];

describe("chart and subreport dialog", () => {
  it("inserts a chart of the first list's columns", () => {
    const insert = vi.fn();
    const submit = show(<PartDialog part="chart" lists={lists} insert={insert} close={() => {}} />);
    act(() => submit.click());
    expect(insert.mock.calls[0][0]).toContain('label: "id", value: "name")');
  });
  it("offers a column of numbers as the chart's values", () => {
    const insert = vi.fn();
    const sales = [{ path: "sales", keys: ["day", "customer", "amount"], numbers: ["amount"] }];
    const submit = show(<PartDialog part="chart" lists={sales} insert={insert} close={() => {}} />);
    act(() => submit.click());
    expect(insert.mock.calls[0][0]).toContain('label: "day", value: "amount")');
  });
  it("matches lines to parents and leaves the matching column out", () => {
    const insert = vi.fn();
    const submit = show(<PartDialog part="subreport" lists={lists} insert={insert} close={() => {}} />);
    act(() => submit.click());
    const code = insert.mock.calls[0][0] as string;
    expect(code).toContain('key: "id",\n  match: "customer_id",');
    expect(code).toContain("columns: 2,");
  });
  it("waits for the data to have a list", () => {
    expect(show(<PartDialog part="chart" lists={[]} insert={() => {}} close={() => {}} />).disabled).toBe(true);
  });
});
