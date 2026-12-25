// @vitest-environment happy-dom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { PublishDialog } from "./PublishDialog";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let unmount = () => {};
afterEach(() => {
  unmount();
  localStorage.clear();
});

function show(secret = { current: { key: "", password: "" } }) {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  unmount = () => {
    act(() => root.unmount());
    host.remove();
  };
  act(() => root.render(<PublishDialog id={1} name="bill" secret={secret} keepData={() => {}} close={() => {}} />));
  return host;
}

/** Types as a person would, so that React sees it. */
function type(input: HTMLInputElement | HTMLSelectElement, value: string) {
  const proto = input instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  act(() => {
    Object.getOwnPropertyDescriptor(proto, "value")!.set!.call(input, value);
    input.dispatchEvent(new Event(input instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
  });
}

const field = (host: HTMLElement, label: string) =>
  [...host.querySelectorAll("label")].find((l) => l.textContent?.startsWith(label))!.querySelector<HTMLInputElement>("input, select")!;

const submit = (host: HTMLElement) =>
  act(async () => {
    host.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  });

describe("publishing", () => {
  it("sends a username and password, and says that the version waits", async () => {
    vi.mocked(invoke).mockResolvedValue({
      answer: { template: "bill", version: "2", draft: false, state: "pending", example: {}, params: [], warnings: [] },
      files: ["report.typ"],
      fonts: [],
    });
    const secret = { current: { key: "", password: "" } };
    const host = show(secret);
    type(field(host, "Username"), "pia");
    type(field(host, "Password"), "a password");
    type(field(host, "Version"), "2");
    await submit(host);
    const sent = vi.mocked(invoke).mock.lastCall![1] as { target: Record<string, string> };
    expect(sent.target).toEqual({
      server: "http://127.0.0.1:8080",
      user: "pia",
      password: "a password",
      name: "bill",
      version: "2",
    });
    expect(host.textContent).toContain("Sent for approval: bill 2");
    expect(host.textContent).toContain("until an approver accepts it");
    // The password is held by the window, and only the username is written down.
    expect(secret.current.password).toBe("a password");
    expect(JSON.stringify({ ...localStorage })).not.toContain("a password");
  });

  it("can use a key instead", () => {
    const host = show();
    type(field(host, "Sign in with"), "key");
    expect(field(host, "Publish key").type).toBe("password");
    expect(host.textContent).not.toContain("Username:");
    expect([...host.querySelectorAll("label")].some((l) => l.textContent === "Username")).toBe(false);
  });
});
