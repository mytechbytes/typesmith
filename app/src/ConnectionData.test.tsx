// @vitest-environment happy-dom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { ConnectionData } from "./ConnectionData";
import { entry, fitted, unnamed, type Definition } from "./datasets";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const definition: Definition = {
  connection: "shop",
  params: [],
  entries: [{ ...entry(), name: "invoice", rows: "one", sql: "select 1" }],
};

test("the batch's query is fitted to its connection and its names are asked for", () => {
  const batch = { ...entry(), sql: "select 1 where m = :month", records: "data", path: "x" };
  const whole = { ...definition, batch };
  expect(unnamed(whole)).toEqual(["month"]);
  expect(fitted(whole, "sqlite").batch).toMatchObject({ sql: batch.sql, records: "", path: "" });
  expect(fitted(whole, "rest").batch).toMatchObject({ sql: "", records: "data", path: "x" });
  expect(fitted(definition, "sqlite")).not.toHaveProperty("batch");
});

test("a batch is set up and saved, and can be taken away", async () => {
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "connection_list") return [{ connection: { name: "shop", type: "sqlite", path: "shop.db" } }];
    if (command === "report_info") return { definition, problem: null, carried: null, from_file: false };
    return true;
  });
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () => root.render(<ConnectionData document={1} version="1" filled={() => {}} manage={() => {}} />));

  const labelled = (text: string) => [...host.querySelectorAll("label")].find((l) => l.textContent?.trim() === text)!;
  const click = (element: Element) => act(async () => (element as HTMLElement).click());
  const type = (element: HTMLInputElement | HTMLTextAreaElement, value: string) =>
    act(async () => {
      // React notices a value set the way a browser sets one.
      Object.getOwnPropertyDescriptor(Object.getPrototypeOf(element), "value")!.set!.call(element, value);
      element.dispatchEvent(new Event("input", { bubbles: true }));
    });
  const save = () => click([...host.querySelectorAll("button")].find((b) => b.textContent === "Save data settings")!);
  const saved = () =>
    vi.mocked(invoke).mock.calls.filter(([command]) => command === "report_save").map(([, args]) => (args as { definition: Definition }).definition);

  const tick = () => labelled("One PDF for each row of a query").querySelector("input")!;
  await click(tick());
  await type(host.querySelector('textarea[aria-label="Query of the batch"]')!, "select no, mail from invoices");
  await type(labelled("Column that names each PDF").querySelector("input")!, "no");
  await type(labelled("Column of email addresses").querySelector("input")!, "mail");
  await save();
  expect(saved()[0].batch).toMatchObject({ sql: "select no, mail from invoices", name: "no", email: "mail" });

  await click(tick());
  await save();
  expect(saved()[1]).not.toHaveProperty("batch");
  await act(async () => root.unmount());
});
