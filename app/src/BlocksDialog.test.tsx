// @vitest-environment happy-dom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { BlocksDialog } from "./BlocksDialog";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

afterEach(() => {
  document.body.innerHTML = "";
});

it("saves a chosen block before inserting it", async () => {
  vi.mocked(invoke).mockResolvedValue([{ name: "footer", text: "Thank you" }]);
  const insert = vi.fn();
  const changed = vi.fn();
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () => root.render(<BlocksDialog insert={insert} changed={changed} close={() => {}} />));
  const pick = host.querySelector("select")!;
  await act(async () => {
    pick.value = "footer";
    pick.dispatchEvent(new Event("change", { bubbles: true }));
  });
  const button = [...host.querySelectorAll("button")].find((b) => b.textContent === "Insert")!;
  await act(async () => button.click());
  expect(invoke).toHaveBeenLastCalledWith("block_save", { name: "footer", text: "Thank you" });
  expect(changed).toHaveBeenCalled();
  expect(insert).toHaveBeenCalledWith("footer");
  act(() => root.unmount());
});
