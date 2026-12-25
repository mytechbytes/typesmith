"use strict";

// The server's page at /admin, and the screens of TypeSmith Server Manager. In
// the app, requests go through the app itself, to the server that was chosen.

// Everything shown is put in as text, never as markup: names, keys' labels and
// failure messages come from other people.

const KEY = "typesmith.admin";
const SERVERS = "typesmith.servers";
const app = window.__TAURI__?.core;
const view = document.getElementById("view");
const nav = document.getElementById("nav");
const signIn = document.getElementById("sign-in");
const message = document.getElementById("message");
// The app keeps the key only while it is open.
let key = app ? "" : (sessionStorage.getItem(KEY) ?? "");
let server = "";

function element(tag, props = {}, ...children) {
  const made = Object.assign(document.createElement(tag), props);
  made.append(...children.filter((child) => child !== null && child !== undefined));
  return made;
}

function say(text, bad = false) {
  message.textContent = text;
  message.hidden = !text;
  message.classList.toggle("bad", bad);
}

/** Asks a question in the page. Gives null if cancelled. */
function ask(text, typed = false) {
  const dialog = document.getElementById("question");
  const input = document.getElementById("answer");
  document.getElementById("asked").textContent = text;
  input.hidden = !typed;
  input.value = "";
  return new Promise((resolve) => {
    let answer = null;
    document.getElementById("yes").onclick = () => {
      answer = typed ? input.value : true;
      dialog.close();
    };
    document.getElementById("no").onclick = () => dialog.close();
    input.onkeydown = (event) => {
      if (event.key === "Enter") document.getElementById("yes").click();
    };
    dialog.onclose = () => resolve(answer);
    dialog.showModal();
  });
}

function signOut() {
  key = "";
  sessionStorage.removeItem(KEY);
  document.getElementById("where").textContent = "";
  view.replaceChildren();
  nav.hidden = true;
  signIn.hidden = false;
}

async function request(method, path, body) {
  const sent = body === undefined ? null : JSON.stringify(body);
  if (app) return app.invoke("request", { server, key, method, path, body: sent });
  const response = await fetch(path, {
    method,
    cache: "no-store",
    headers: { Authorization: `Bearer ${key}` },
    body: sent,
  });
  return { status: response.status, body: await response.text() };
}

/** Why a request was refused. A key the server will not take is dropped. */
function refusal(status, text) {
  let answer = {};
  try {
    answer = JSON.parse(text);
  } catch {
    // Not from a TypeSmith Server.
  }
  if (status === 401 || status === 403) signOut();
  return new Error([answer.message ?? `The server answered ${status}.`, ...(answer.problems ?? [])].join("\n"));
}

async function send(method, path, body) {
  const { status, body: text } = await request(method, path, body);
  if (status < 200 || status > 299) throw refusal(status, text);
  return JSON.parse(text);
}

async function savePdf(id) {
  if (app) return app.invoke("save_pdf", { server, key, id });
  const response = await fetch(`/api/v1/jobs/${id}/pdf`, { headers: { Authorization: `Bearer ${key}` } });
  if (!response.ok) throw refusal(response.status, await response.text());
  const url = URL.createObjectURL(await response.blob());
  element("a", { href: url, download: `${id}.pdf` }).click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

const get = (path) => send("GET", path);
const admin = (path) => `/api/v1/admin/${path}`;

/** Does something a person asked for, and shows what went wrong. */
async function act(work, done = "") {
  say("");
  try {
    await work();
    say(done);
  } catch (error) {
    // The app gives its own failures as text.
    say(error.message ?? String(error), true);
  }
}

function button(label, onclick) {
  return element("button", { type: "button", textContent: label, onclick });
}

function table(headings, rows, empty) {
  if (!rows.length) return element("p", { className: "hint", textContent: empty });
  return element(
    "div",
    { className: "scroll" },
    element(
      "table",
      {},
      element("thead", {}, element("tr", {}, ...headings.map((h) => element("th", { textContent: h })))),
      element(
        "tbody",
        {},
        ...rows.map((cells) =>
          element("tr", {}, ...cells.map((cell) => element("td", {}, cell instanceof Node ? cell : String(cell ?? "")))),
        ),
      ),
    ),
  );
}

async function overview() {
  const status = await get(admin("status"));
  const rows = [
    ["Version", status.version],
    ["Running for", `${Math.floor(status.uptime_seconds / 3600)} h ${Math.floor(status.uptime_seconds / 60) % 60} min`],
    ["Workers busy", `${status.workers_busy} of ${status.workers}`],
    ...Object.entries(status.jobs).map(([name, count]) => [`Jobs ${name}`, count]),
  ];
  return [
    element("h2", { textContent: "Overview" }),
    status.restart_needed ? element("p", { textContent: "Settings have changed. Restart from Settings to use them." }) : null,
    table(["", ""], rows, ""),
    button("Refresh", () => act(show)),
  ];
}

async function templates() {
  const { templates: listed } = await get(admin("templates"));
  const rows = listed.map((t) => [
    element("a", { href: `#templates/${encodeURIComponent(t.name)}`, textContent: t.name }),
    t.active ?? "none",
    t.versions,
  ]);
  return [
    element("h2", { textContent: "Templates" }),
    table(["Name", "Active version", "Versions"], rows, "Nothing has been published."),
    element("p", { className: "hint", textContent: "Publish from Studio, or with the template publish command." }),
  ];
}

async function template(name) {
  const path = admin(`templates/${encodeURIComponent(name)}`);
  const { versions } = await get(path);
  const change = (action, body, done) => act(async () => {
    await send("POST", `${path}/${action}`, body);
    await show();
  }, done);
  const rows = versions.map((v) => [
    v.version,
    [v.active ? "active" : "", v.draft ? "draft" : ""].filter(Boolean).join(", "),
    v.published_at,
    v.tags.join(", "),
    element(
      "div",
      { className: "actions" },
      v.active || v.draft
        ? null
        : button("Make active", async () => {
            if (await ask(`Render ${name} with version ${v.version} from now on?`))
              change("activate", { version: v.version }, `${v.version} is now active.`);
          }),
      button("Tag…", async () => {
        const tag = await ask(`Tag for ${name} ${v.version}`, true);
        if (tag) change("tags", { version: v.version, tag }, "Tagged.");
      }),
    ),
  ]);
  return [
    element("h2", { textContent: name }),
    table(["Version", "State", "Published", "Tags", ""], rows, "No versions."),
    button("Roll back", async () => {
      if (await ask(`Go back to the version of ${name} that was active before?`)) change("rollback", {}, "Rolled back.");
    }),
  ];
}

async function keys() {
  const { keys: listed } = await get(admin("keys"));
  const made = element("div", { className: "new-key", hidden: true });
  const label = element("input", { placeholder: "Label, such as billing", maxLength: 100 });
  const scope = element(
    "select",
    { ariaLabel: "Kind of key" },
    element("option", { value: "render", textContent: "Render" }),
    element("option", { value: "publish", textContent: "Publish" }),
  );
  const create = element("form", {}, label, scope, element("button", { textContent: "Create key" }));
  const rows = () =>
    listed.map((k) => [
      k.id,
      k.scope,
      k.name,
      k.created_at,
      k.revoked_at
        ? `revoked ${k.revoked_at}`
        : k.id === key.split("_")[1]
          ? "in use here"
          : button("Revoke", async () => {
            if (await ask(`Revoke key ${k.id} ${k.name}? Whatever uses it stops working at once.`))
              act(async () => {
                await send("DELETE", admin(`keys/${k.id}`));
                await show();
              }, "Revoked.");
          }),
    ]);
  const headings = ["Id", "Kind", "Label", "Made", ""];
  let list = table(headings, rows(), "No keys.");
  create.onsubmit = (event) => {
    event.preventDefault();
    act(async () => {
      const answer = await send("POST", admin("keys"), { scope: scope.value, name: label.value });
      made.replaceChildren(
        element("strong", { textContent: "Copy this key now. It is not shown again." }),
        element("p", {}, element("code", { textContent: answer.key })),
      );
      made.hidden = false;
      // Redrawing the page would take the key away, so only the list is.
      listed.splice(0, listed.length, ...(await get(admin("keys"))).keys);
      const next = table(headings, rows(), "No keys.");
      list.replaceWith(next);
      list = next;
      label.value = "";
    });
  };
  return [
    element("h2", { textContent: "Keys" }),
    create,
    made,
    list,
    element("p", { className: "hint", textContent: "Admin keys are made only on the server’s machine." }),
  ];
}

let wanted = "";

async function jobs() {
  const { jobs: listed } = await get(`/api/v1/jobs${wanted ? `?status=${wanted}` : ""}`);
  const filter = element(
    "select",
    { ariaLabel: "Status" },
    ...["", "queued", "running", "done", "failed", "cancelled"].map((value) =>
      element("option", { value, textContent: value || "Every status", selected: value === wanted }),
    ),
  );
  filter.onchange = () => {
    wanted = filter.value;
    act(show);
  };
  const change = (id, action) => act(async () => {
    await send("POST", `/api/v1/jobs/${id}/${action}`);
    await show();
  });
  const rows = listed.map((j) => [
    element("code", { textContent: j.id.slice(0, 8), title: j.id }),
    `${j.template} ${j.version}`,
    j.status,
    j.attempts,
    j.created_at,
    j.failure ? [j.failure.message, ...(j.failure.problems ?? [])].join(" ") : "",
    element(
      "div",
      { className: "actions" },
      j.status === "done" ? button("PDF", () => act(() => savePdf(j.id))) : null,
      j.status === "queued" || j.status === "running" ? button("Cancel", () => change(j.id, "cancel")) : null,
      j.status === "failed" || j.status === "cancelled" ? button("Retry", () => change(j.id, "retry")) : null,
    ),
  ]);
  return [
    element("h2", { textContent: "Jobs" }),
    element("div", { className: "actions" }, filter, button("Refresh", () => act(show))),
    table(["Job", "Template", "Status", "Attempts", "Made", "Why it failed", ""], rows, "No jobs."),
    element("p", { className: "hint", textContent: "The newest 200 are listed." }),
  ];
}

async function settings() {
  const shown = await get(admin("settings"));
  const inputs = Object.entries(shown.limits).map(([name, limit]) => {
    const input = element("input", {
      type: "number",
      ariaLabel: name,
      min: limit.least,
      max: limit.most,
      value: limit.after_restart,
      disabled: limit.source === "option",
    });
    return { name, limit, input };
  });
  const rows = inputs.map(({ name, limit, input }) => [
    element("code", { textContent: name }),
    input,
    limit.value === limit.after_restart ? limit.value : `${limit.value} until restart`,
    limit.source,
    limit.source === "admin" ? button("Undo", () => save({ [name]: null })) : null,
  ]);
  const save = (changes) => act(async () => {
    await send("PATCH", admin("settings"), changes);
    await show();
  }, "Saved. Restart to use it.");
  const form = element(
    "form",
    {},
    table(["Limit", "Value", "In use now", "Set by", ""], rows, ""),
    element("button", { textContent: "Save changes" }),
  );
  form.onsubmit = (event) => {
    event.preventDefault();
    const changes = Object.fromEntries(
      inputs
        .filter(({ limit, input }) => !input.disabled && input.value !== "" && Number(input.value) !== limit.after_restart)
        .map(({ name, input }) => [name, Number(input.value)]),
    );
    if (Object.keys(changes).length) save(changes);
    else say("Nothing was changed.");
  };
  return [
    element("h2", { textContent: "Settings" }),
    form,
    button("Restart server", async () => {
      if (await ask("Restart the server? Requests are refused until it is back.")) act(restart, "Restarted.");
    }),
    element("p", {
      className: "hint",
      textContent: `Listening on ${shown.listen}. Data in ${shown.data_dir}. PDFs of jobs in ${shown.storage === "s3" ? "S3" : "the data folder"}. Connections: ${shown.connections.join(", ") || "none"}. These are set in config.toml.`,
    }),
  ];
}

async function restart() {
  const { uptime_seconds: before } = await get(admin("status"));
  const asked = Date.now();
  await send("POST", admin("restart"));
  say("Restarting…");
  while (Date.now() - asked < 150_000) {
    await new Promise((resolve) => setTimeout(resolve, 500));
    try {
      const { uptime_seconds: now } = await get(admin("status"));
      // A new start has been running for no longer than this wait.
      if (now < before || now * 1000 <= Date.now() - asked) return show();
    } catch (error) {
      if (!key) throw error;
    }
  }
  throw new Error("The server has not come back. Look at its log.");
}

const pages = { overview, templates, keys, jobs, settings };
let showing = 0;

async function show() {
  if (!key) return;
  const [page, name] = location.hash.slice(1).split("/");
  const current = pages[page] ? page : "overview";
  for (const link of nav.querySelectorAll("a")) link.toggleAttribute("aria-current", link.hash === `#${current}`);
  const turn = ++showing;
  const content = current === "templates" && name ? await template(decodeURIComponent(name)) : await pages[current]();
  // A slower page asked for earlier must not take the place of this one.
  if (turn === showing) view.replaceChildren(...content.filter(Boolean));
}

const known = () => JSON.parse(localStorage.getItem(SERVERS) ?? "[]");

/** The servers signed in to before, the last one first. */
function offerServers() {
  const list = known();
  document.getElementById("servers").replaceChildren(...list.map((value) => element("option", { value })));
  document.getElementById("server").value = list[0] ?? "";
  warn();
}

function warn() {
  const address = document.getElementById("server").value.trim();
  document.getElementById("unsafe").hidden = !/^http:\/\/(?!(127\.0\.0\.1|localhost|\[::1\])([:/]|$))/.test(address);
}

async function enter() {
  await get(admin("status"));
  if (app) {
    localStorage.setItem(SERVERS, JSON.stringify([server, ...known().filter((s) => s !== server)].slice(0, 20)));
    document.getElementById("where").textContent = server;
    offerServers();
  } else {
    sessionStorage.setItem(KEY, key);
  }
  signIn.hidden = true;
  nav.hidden = false;
  await show();
}

signIn.onsubmit = (event) => {
  event.preventDefault();
  const input = document.getElementById("key");
  server = document.getElementById("server").value.trim().replace(/\/+$/, "");
  key = input.value.trim();
  input.value = "";
  act(enter);
};
document.getElementById("sign-out").onclick = () => {
  signOut();
  say("");
};
window.onhashchange = () => act(show);

if (app) {
  for (const part of document.querySelectorAll(".app-only")) part.hidden = false;
  const address = document.getElementById("server");
  address.required = true;
  address.oninput = warn;
  offerServers();
}
if (key) act(enter);
else signOut();
