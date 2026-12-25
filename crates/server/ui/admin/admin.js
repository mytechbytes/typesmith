"use strict";

// The server's page at /admin, and the screens of TypeSmith Server Manager. In
// the app, requests go through the app itself, to the server that was chosen.

// Everything shown is put in as text, never as markup: names, keys' labels and
// failure messages come from other people.

const KEY = "typesmith.admin";
const SERVERS = "typesmith.servers";
const app = window.__TAURI__?.core;
const view = document.getElementById("view");
const side = document.getElementById("side");
const nav = document.getElementById("nav");
const signInPage = document.getElementById("sign-in-page");
const signIn = document.getElementById("sign-in");
const message = document.getElementById("message");
// The app keeps the key only while it is open.
let key = app ? "" : (sessionStorage.getItem(KEY) ?? "");
let server = "";

// The looks of things, from the Tailwind Plus components.
const FIELD =
  "block w-full rounded-md bg-white px-3 py-1.5 text-base text-gray-900 outline-1 -outline-offset-1 outline-gray-300 placeholder:text-gray-400 focus:outline-2 focus:-outline-offset-2 focus:outline-indigo-600 sm:text-sm/6 dark:bg-white/5 dark:text-white dark:outline-white/10 dark:placeholder:text-gray-500 dark:focus:outline-indigo-500";
const PRIMARY =
  "rounded-md bg-indigo-600 px-3 py-2 text-sm font-semibold text-white shadow-xs hover:bg-indigo-500 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600 dark:bg-indigo-500 dark:shadow-none dark:hover:bg-indigo-400 dark:focus-visible:outline-indigo-500";
const SECONDARY =
  "rounded-md bg-white px-2.5 py-1.5 text-sm font-semibold text-gray-900 shadow-xs inset-ring inset-ring-gray-300 hover:bg-gray-50 dark:bg-white/10 dark:text-white dark:shadow-none dark:inset-ring-white/5 dark:hover:bg-white/20";
const CARD = "rounded-lg bg-white shadow-sm dark:bg-gray-800/50 dark:shadow-none dark:outline dark:-outline-offset-1 dark:outline-white/10";
const HINT = "mt-4 text-sm/6 text-gray-500 dark:text-gray-400";
const ALERT = {
  good: "mb-6 rounded-md bg-green-50 p-4 text-sm font-medium whitespace-pre-wrap text-green-800 dark:bg-green-500/10 dark:text-green-300",
  bad: "mb-6 rounded-md bg-red-50 p-4 text-sm font-medium whitespace-pre-wrap text-red-800 dark:bg-red-500/15 dark:text-red-300",
  warning: "mb-6 rounded-md bg-yellow-50 p-4 text-sm font-medium text-yellow-800 dark:bg-yellow-500/10 dark:text-yellow-300",
};
const BADGE = "inline-flex items-center rounded-md px-2 py-1 text-xs font-medium inset-ring ";
const COLOURS = {
  gray: "bg-gray-50 text-gray-600 inset-ring-gray-500/10 dark:bg-gray-400/10 dark:text-gray-400 dark:inset-ring-gray-400/20",
  green: "bg-green-50 text-green-700 inset-ring-green-600/20 dark:bg-green-400/10 dark:text-green-400 dark:inset-ring-green-500/20",
  red: "bg-red-50 text-red-700 inset-ring-red-600/10 dark:bg-red-400/10 dark:text-red-400 dark:inset-ring-red-400/20",
  yellow: "bg-yellow-50 text-yellow-800 inset-ring-yellow-600/20 dark:bg-yellow-400/10 dark:text-yellow-500 dark:inset-ring-yellow-400/20",
  blue: "bg-blue-50 text-blue-700 inset-ring-blue-700/10 dark:bg-blue-400/10 dark:text-blue-400 dark:inset-ring-blue-400/30",
};
const STATES = { active: "green", done: "green", failed: "red", queued: "yellow", running: "blue", draft: "yellow" };

function element(tag, props = {}, ...children) {
  const made = Object.assign(document.createElement(tag), props);
  made.append(...children.filter((child) => child !== null && child !== undefined));
  return made;
}

function say(text, bad = false) {
  message.textContent = text;
  message.hidden = !text;
  message.className = bad ? ALERT.bad : ALERT.good;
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
  side.hidden = true;
  signInPage.hidden = false;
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

function button(label, onclick, look = SECONDARY) {
  return element("button", { type: "button", className: look, textContent: label, onclick });
}

const badge = (text) => element("span", { className: BADGE + COLOURS[STATES[text] ?? "gray"], textContent: text });
const hint = (text) => element("p", { className: HINT, textContent: text });
const code = (text, title = "") => element("code", { className: "text-xs", textContent: text, title });

/** The top of a page: what it is, and what can be done to all of it. */
function heading(title, ...actions) {
  return element(
    "div",
    { className: "mb-6 flex flex-wrap items-center justify-between gap-3" },
    element("h2", { className: "text-2xl font-bold tracking-tight wrap-anywhere", textContent: title }),
    element("div", { className: "flex flex-wrap gap-2" }, ...actions),
  );
}

function table(headings, rows, empty) {
  if (!rows.length) {
    const dashed = "rounded-lg border-2 border-dashed border-gray-300 p-10 text-center text-sm text-gray-500 dark:border-white/15 dark:text-gray-400";
    return element("p", { className: dashed, textContent: empty });
  }
  const th = "px-3 py-3.5 text-left text-sm font-semibold first:pl-4 sm:first:pl-6";
  const td = "px-3 py-4 text-sm text-gray-500 first:pl-4 first:font-medium first:text-gray-900 sm:first:pl-6 dark:text-gray-400 dark:first:text-white";
  return element(
    "div",
    { className: `overflow-hidden ${CARD}` },
    element(
      "div",
      { className: "overflow-x-auto" },
      element(
        "table",
        { className: "min-w-full divide-y divide-gray-300 dark:divide-white/15" },
        element(
          "thead",
          { className: "bg-gray-50 dark:bg-gray-800/75" },
          element("tr", {}, ...headings.map((h) => element("th", { className: th, textContent: h }))),
        ),
        element(
          "tbody",
          { className: "divide-y divide-gray-200 dark:divide-white/10" },
          ...rows.map((cells) =>
            element("tr", {}, ...cells.map((cell) => element("td", { className: td }, cell instanceof Node ? cell : String(cell ?? "")))),
          ),
        ),
      ),
    ),
  );
}

const actions = (...buttons) => element("div", { className: "flex justify-end gap-2 whitespace-nowrap" }, ...buttons);

async function overview() {
  const status = await get(admin("status"));
  const figures = [
    ["Version", status.version],
    ["Running for", `${Math.floor(status.uptime_seconds / 3600)} h ${Math.floor(status.uptime_seconds / 60) % 60} min`],
    ["Workers busy", `${status.workers_busy} of ${status.workers}`],
    ...Object.entries(status.jobs).map(([name, count]) => [`Jobs ${name}`, count]),
  ];
  return [
    heading("Overview", button("Refresh", () => act(show))),
    status.restart_needed
      ? element("p", { className: ALERT.warning, textContent: "Settings have changed. Restart from Settings to use them." })
      : null,
    element(
      "dl",
      { className: "grid grid-cols-2 gap-4 sm:grid-cols-3" },
      ...figures.map(([name, value]) =>
        element(
          "div",
          { className: `overflow-hidden px-4 py-5 sm:p-6 ${CARD}` },
          element("dt", { className: "truncate text-sm font-medium text-gray-500 dark:text-gray-400", textContent: name }),
          element("dd", { className: "mt-1 text-2xl font-semibold tracking-tight sm:text-3xl", textContent: String(value) }),
        ),
      ),
    ),
  ];
}

async function templates() {
  const { templates: listed } = await get(admin("templates"));
  const rows = listed.map((t) => [
    element("a", {
      href: `#templates/${encodeURIComponent(t.name)}`,
      className: "font-semibold text-indigo-600 hover:text-indigo-500 dark:text-indigo-400",
      textContent: t.name,
    }),
    t.active ?? "none",
    t.versions,
  ]);
  return [
    heading("Templates"),
    table(["Name", "Active version", "Versions"], rows, "Nothing has been published."),
    hint("Publish from Studio, or with the template publish command."),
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
    element("div", { className: "flex gap-1" }, ...[v.active && "active", v.draft && "draft"].filter(Boolean).map(badge)),
    v.published_at,
    v.tags.join(", "),
    actions(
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
    heading(
      name,
      button("Roll back", async () => {
        if (await ask(`Go back to the version of ${name} that was active before?`)) change("rollback", {}, "Rolled back.");
      }),
    ),
    table(["Version", "State", "Published", "Tags", ""], rows, "No versions."),
  ];
}

async function keys() {
  const { keys: listed } = await get(admin("keys"));
  const made = element("div", {
    className: "mb-6 rounded-md bg-indigo-50 p-4 text-sm wrap-anywhere dark:bg-indigo-500/15",
    hidden: true,
  });
  const label = element("input", {
    className: `sm:max-w-xs ${FIELD}`,
    placeholder: "Label, such as billing",
    maxLength: 100,
  });
  const scope = element(
    "select",
    { ariaLabel: "Kind of key", className: `sm:max-w-40 ${FIELD}` },
    element("option", { value: "render", textContent: "Render" }),
    element("option", { value: "publish", textContent: "Publish" }),
  );
  const create = element(
    "form",
    { className: "mb-6 flex flex-col gap-3 sm:flex-row" },
    label,
    scope,
    element("button", { className: `shrink-0 ${PRIMARY}`, textContent: "Create key" }),
  );
  const rows = () =>
    listed.map((k) => [
      k.id,
      badge(k.scope),
      k.name,
      k.created_at,
      k.revoked_at
        ? `revoked ${k.revoked_at}`
        : k.id === key.split("_")[1]
          ? "in use here"
          : actions(button("Revoke", async () => {
            if (await ask(`Revoke key ${k.id} ${k.name}? Whatever uses it stops working at once.`))
              act(async () => {
                await send("DELETE", admin(`keys/${k.id}`));
                await show();
              }, "Revoked.");
          })),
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
    heading("Keys"),
    create,
    made,
    list,
    hint("Admin keys are made only on the server’s machine."),
  ];
}

let wanted = "";

async function jobs() {
  const { jobs: listed } = await get(`/api/v1/jobs${wanted ? `?status=${wanted}` : ""}`);
  const filter = element(
    "select",
    { ariaLabel: "Status", className: `w-40! ${FIELD}` },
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
    code(j.id.slice(0, 8), j.id),
    `${j.template} ${j.version}`,
    badge(j.status),
    j.attempts,
    j.created_at,
    j.failure ? [j.failure.message, ...(j.failure.problems ?? [])].join(" ") : "",
    actions(
      j.status === "done" ? button("PDF", () => act(() => savePdf(j.id))) : null,
      j.status === "queued" || j.status === "running" ? button("Cancel", () => change(j.id, "cancel")) : null,
      j.status === "failed" || j.status === "cancelled" ? button("Retry", () => change(j.id, "retry")) : null,
    ),
  ]);
  return [
    heading("Jobs", filter, button("Refresh", () => act(show))),
    table(["Job", "Template", "Status", "Attempts", "Made", "Why it failed", ""], rows, "No jobs."),
    hint("The newest 200 are listed."),
  ];
}

async function settings() {
  const shown = await get(admin("settings"));
  const inputs = Object.entries(shown.limits).map(([name, limit]) => {
    const input = element("input", {
      type: "number",
      className: `min-w-32 max-w-40 disabled:opacity-50 ${FIELD}`,
      ariaLabel: name,
      min: limit.least,
      max: limit.most,
      value: limit.after_restart,
      disabled: limit.source === "option",
    });
    return { name, limit, input };
  });
  const rows = inputs.map(({ name, limit, input }) => [
    code(name),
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
    element("div", { className: "mt-4" }, element("button", { className: PRIMARY, textContent: "Save changes" })),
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
    heading(
      "Settings",
      button("Restart server", async () => {
        if (await ask("Restart the server? Requests are refused until it is back.")) act(restart, "Restarted.");
      }),
    ),
    form,
    hint(
      `Listening on ${shown.listen}. Data in ${shown.data_dir}. PDFs of jobs in ${shown.storage === "s3" ? "S3" : "the data folder"}. Connections: ${shown.connections.join(", ") || "none"}. These are set in config.toml.`,
    ),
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
  signInPage.hidden = true;
  side.hidden = false;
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
for (const id of ["sign-out", "sign-out-wide"]) {
  document.getElementById(id).onclick = () => {
    signOut();
    say("");
  };
}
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
