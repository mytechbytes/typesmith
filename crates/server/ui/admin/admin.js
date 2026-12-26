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
// A key, or the token of a signed-in user. The app keeps it only while open.
let key = app ? "" : (sessionStorage.getItem(KEY) ?? "");
let server = "";
// Who is signed in, and what they may do.
let me = { id: "", user: null, permissions: [] };
const can = (...wanted) => wanted.some((permission) => me.permissions.includes(permission));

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
const STATES = { active: "green", done: "green", failed: "red", queued: "yellow", running: "blue", draft: "yellow", pending: "yellow", rejected: "red" };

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
  input.type = typed === "password" ? "password" : "text";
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
  me = { id: "", user: null, permissions: [] };
  side.hidden = true;
  signInPage.hidden = false;
  if (app) thisComputer().catch(() => {});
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

/** Why a request was refused. A key or sign-in no longer taken is dropped. */
function refusal(status, text) {
  let answer = {};
  try {
    answer = JSON.parse(text);
  } catch {
    // Not from a TypeSmith Server.
  }
  if (status === 401) signOut();
  return new Error([answer.message ?? `The server answered ${status}.`, ...(answer.problems ?? [])].join("\n"));
}

async function send(method, path, body) {
  const { status, body: text } = await request(method, path, body);
  if (status < 200 || status > 299) throw refusal(status, text);
  return JSON.parse(text);
}

/** Saves the PDF at `path` as `name`. With a `body` of JSON text, it is sent. */
async function savePdf(path, name, body = null) {
  if (app) {
    const refused = await app.invoke("save_pdf", { server, key, path, body, name });
    if (refused) throw refusal(refused.status, refused.body);
    return;
  }
  const response = await fetch(path, {
    method: body === null ? "GET" : "POST",
    cache: "no-store",
    headers: { Authorization: `Bearer ${key}` },
    body,
  });
  if (!response.ok) throw refusal(response.status, await response.text());
  const url = URL.createObjectURL(await response.blob());
  element("a", { href: url, download: name }).click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** Sends a file as it is. */
async function upload(path, file) {
  let answer;
  if (app) {
    const headers = { server, key, path };
    answer = await app.invoke("upload", new Uint8Array(await file.arrayBuffer()), { headers });
  } else {
    const response = await fetch(path, { method: "POST", cache: "no-store", headers: { Authorization: `Bearer ${key}` }, body: file });
    answer = { status: response.status, body: await response.text() };
  }
  if (answer.status < 200 || answer.status > 299) throw refusal(answer.status, answer.body);
  return JSON.parse(answer.body);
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

const badge = (kind, text = kind) => element("span", { className: BADGE + COLOURS[STATES[kind] ?? "gray"], textContent: text });
const hint = (text) => element("p", { className: HINT, textContent: text });
const code = (text, title = "") => element("code", { className: "text-xs", textContent: text, title });

const LINK = "text-sm font-semibold text-indigo-600 hover:text-indigo-500 dark:text-indigo-400 dark:hover:text-indigo-300";
const textButton = (label, onclick, look = LINK) => button(label, onclick, look);

/** A time the server gave, as read here or in `zone`. */
const when = (time, zone) =>
  new Date(time).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", timeZone: zone });

/**
 * A part of a page that keeps itself current: often while something is in
 * hand, now and then otherwise. `draw` gives its nodes and whether it is busy.
 */
async function live(draw) {
  const holder = element("div");
  let shown = "";
  const fill = async () => {
    const { nodes, busy } = await draw();
    const drawn = element("div", {}, ...nodes);
    // Only what changed is redrawn, so that a button stays under the pointer.
    if (drawn.innerHTML !== shown) {
      shown = drawn.innerHTML;
      holder.replaceChildren(...drawn.childNodes);
    }
    return busy;
  };
  const again = (busy) =>
    setTimeout(async () => {
      // Another page has been drawn, or nobody is signed in.
      if (!holder.isConnected || !key) return;
      if (document.hidden) return again(busy);
      try {
        again(await fill());
      } catch {
        again(false);
      }
    }, busy ? 2000 : 15000);
  again(await fill());
  holder.refresh = fill;
  return holder;
}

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
  // A column of buttons stays in reach when the table is wider than the window.
  const pinned = (cell, ground) => (headings.at(-1) === "" ? `${cell} sm:last:sticky sm:last:right-0 ${ground}` : cell);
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
          element("tr", {}, ...headings.map((h) => element("th", { className: pinned(th, "last:bg-gray-50 dark:last:bg-gray-800"), textContent: h }))),
        ),
        element(
          "tbody",
          { className: "divide-y divide-gray-200 dark:divide-white/10" },
          ...rows.map((cells) =>
            element("tr", {}, ...cells.map((cell) => element("td", { className: pinned(td, "last:bg-white dark:last:bg-gray-900") }, cell instanceof Node ? cell : String(cell ?? "")))),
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

const link = (href, textContent) =>
  element("a", { href, textContent, className: "font-semibold text-indigo-600 hover:text-indigo-500 dark:text-indigo-400" });
const reportLink = (name) => link(`#templates/${encodeURIComponent(name)}`, name);
const versionAt = (name, version) => `#templates/${encodeURIComponent(name)}/${encodeURIComponent(version)}`;
const reportPath = (name) => admin(`templates/${encodeURIComponent(name)}`);
const states = (v) =>
  element("div", { className: "flex gap-1" }, ...[v.active && "active", v.state !== "approved" && v.state].filter(Boolean).map((s) => badge(s)));

/** Does `action` to a report, and draws the page again. */
const change = (name, action, body, done) =>
  act(async () => {
    await send("POST", `${reportPath(name)}/${action}`, body);
    await show();
  }, done);

async function makeActive(name, version) {
  if (await ask(`Render ${name} with version ${version} from now on?`))
    change(name, "activate", { version }, `${version} is now active.`);
}

const setAutoApprove = (template, enabled) =>
  act(async () => {
    await send("PUT", admin("auto-approve"), { template, enabled });
    await show();
  }, "Saved.");

async function templates() {
  const { templates: listed } = await get(admin("templates"));
  const rows = listed.map((t) => [
    reportLink(t.name),
    t.active ?? "none",
    t.versions,
    t.pending ? badge("pending", `${t.pending} waiting`) : "",
  ]);
  return [
    heading("Templates"),
    can("write") ? uploadForm() : null,
    table(["Name", "Active version", "Versions", ""], rows, "Nothing has been published."),
    hint("Publish from Studio, or with the template publish command."),
  ];
}

async function approvals() {
  const { pending } = await get(admin("pending"));
  const rows = pending.map((w) => [
    reportLink(w.template),
    w.version,
    w.published_at,
    actions(button("Review", () => (location.hash = versionAt(w.template, w.version)))),
  ]);
  return [
    heading("Approvals", button("Refresh", () => act(show))),
    table(["Report", "Version", "Published", ""], rows, "Nothing is waiting to be approved."),
    hint("The longest waiting is first. The version in use goes on rendering until a newer one is accepted."),
  ];
}

async function template(name) {
  const [{ versions }, automatic] = await Promise.all([
    get(reportPath(name)),
    can("admin") ? get(admin("auto-approve")) : null,
  ]);
  const rows = versions.map((v) => [
    link(versionAt(name, v.version), v.version),
    states(v),
    v.published_at,
    v.tags.join(", "),
    can("approve")
      ? actions(
          v.state === "pending" ? button("Review", () => (location.hash = versionAt(name, v.version))) : null,
          v.state === "approved" && !v.active ? button("Make active", () => makeActive(name, v.version)) : null,
          button("Tag…", async () => {
            const tag = await ask(`Tag for ${name} ${v.version}`, true);
            if (tag) change(name, "tags", { version: v.version, tag }, "Tagged.");
          }),
        )
      : "",
  ]);
  const own = automatic?.reports[name];
  const choice = automatic && element(
    "select",
    { id: "auto", className: `w-56! ${FIELD}` },
    ...[
      ["", `As the server (${automatic.server ? "on" : "off"})`],
      ["true", "On"],
      ["false", "Off"],
    ].map(([value, textContent]) => element("option", { value, textContent, selected: value === String(own ?? "") })),
  );
  if (choice) choice.onchange = () => setAutoApprove(name, choice.value === "" ? null : choice.value === "true");
  return [
    heading(
      name,
      can("approve")
        ? button("Roll back", async () => {
            if (await ask(`Go back to the version of ${name} that was active before?`))
              change(name, "rollback", {}, "Rolled back.");
          })
        : null,
    ),
    choice && element(
      "div",
      { className: "mb-6 flex flex-wrap items-center gap-3" },
      element("label", { htmlFor: "auto", className: "text-sm font-medium", textContent: "Auto-approve" }),
      choice,
    ),
    table(["Version", "State", "Published", "Tags", ""], rows, "No versions."),
  ];
}

/** Renders a version with data that can be changed first, and saves the PDF. */
async function preview(name, version) {
  const { data, params } = await get(
    `/api/v1/templates/${encodeURIComponent(name)}/versions/${encodeURIComponent(version)}/example`,
  );
  // A report with queries takes parameters, and any other takes data.
  const kind = params === undefined ? "data" : "params";
  const text = element("textarea", {
    id: "sent",
    rows: 10,
    spellcheck: false,
    className: `font-mono ${FIELD}`,
    value: JSON.stringify(params ?? data ?? {}, null, 2),
  });
  const draw = () =>
    act(async () => {
      try {
        JSON.parse(text.value);
      } catch (error) {
        throw new Error(`That is not JSON. ${error.message}`);
      }
      // Sent as typed, so that no figure is rounded on the way.
      const body = `{"version":${JSON.stringify(version)},"${kind}":${text.value}}`;
      await savePdf(`${reportPath(name)}/preview`, `${name}-${version}.pdf`, body);
    });
  return element(
    "div",
    { className: `mb-6 px-4 py-5 sm:p-6 ${CARD}` },
    element("h3", { className: "text-base font-semibold", textContent: "Preview" }),
    element("label", {
      htmlFor: "sent",
      className: "mt-1 mb-2 block text-sm text-gray-500 dark:text-gray-400",
      textContent: kind === "data" ? "The data to render with, made up from the report." : "The parameters for the report’s queries.",
    }),
    text,
    element("div", { className: "mt-3" }, button("Save PDF", draw)),
  );
}

/** Who did something: the server's own machine, or a key by its label. */
const actor = (keys, id) => {
  if (id === "local") return "the server’s machine";
  if (id.startsWith("user:")) return id.slice(5);
  const label = keys.find((k) => k.id === id)?.name;
  return label ? `${label} (${id})` : `key ${id}`;
};

async function review(name, number) {
  const [{ versions }, { keys: listed }] = await Promise.all([
    get(reportPath(name)),
    // Only an admin sees the keys' labels.
    can("admin") ? get(admin("keys")) : { keys: [] },
  ]);
  const v = versions.find((one) => one.version === number);
  if (!v) throw new Error(`There is no version ${number} of ${name}.`);
  const accept = button(
    "Accept",
    async () => {
      if (await ask(`Accept ${name} ${number}? It becomes the version in use.`))
        change(name, "approve", { version: number }, `Accepted. ${number} is now active.`);
    },
    PRIMARY,
  );
  const reject = button("Reject…", async () => {
    const reason = await ask(`Why is ${name} ${number} rejected?`, true);
    if (reason !== null) change(name, "reject", { version: number, reason }, "Rejected.");
  });
  const rows = v.history.map((e) => [e.action, actor(listed, e.by), e.at, e.note ?? ""]);
  return [
    heading(
      `${name} ${number}`,
      ...(can("approve") && v.state === "pending" ? [reject, accept] : []),
      can("approve") && v.state === "approved" && !v.active ? button("Make active", () => makeActive(name, number)) : null,
    ),
    element("div", { className: "mb-6 flex items-center gap-3 text-sm" }, reportLink(name), states(v)),
    can("approve") ? await preview(name, number) : null,
    element("h3", { className: "mb-3 text-base font-semibold", textContent: "History" }),
    table(["What", "By", "When", "Reason"], rows, "Nothing was recorded for this version."),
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
  const boxes = ["read", "write", "approve"].map((value) =>
    element("input", { type: "checkbox", value, checked: value === "read", className: "size-4 accent-indigo-600" }),
  );
  const chosen = element(
    "div",
    { className: "flex items-center gap-4", role: "group", ariaLabel: "What the key may do" },
    ...boxes.map((box) =>
      element("label", { className: "flex items-center gap-1.5 text-sm font-medium capitalize" }, box, box.value),
    ),
  );
  const create = element(
    "form",
    { className: "mb-6 flex flex-col gap-3 sm:flex-row" },
    label,
    chosen,
    element("button", { className: `shrink-0 ${PRIMARY}`, textContent: "Create key" }),
  );
  const rows = () =>
    listed.map((k) => [
      k.id,
      element("div", { className: "flex max-w-32 flex-wrap gap-1" }, ...k.permissions.map((p) => badge(p))),
      k.name,
      k.created_at,
      k.revoked_at
        ? `revoked ${k.revoked_at}`
        : k.id === me.id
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
      const permissions = boxes.filter((box) => box.checked).map((box) => box.value);
      const answer = await send("POST", admin("keys"), { permissions, name: label.value });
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

const ROLES = ["viewer", "publisher", "approver"];

const field = (type, label, more = {}) =>
  element("input", { type, ariaLabel: label, placeholder: label, required: true, className: `sm:max-w-xs ${FIELD}`, ...more });

const roleChoice = (chosen, look = "w-40!") =>
  element(
    "select",
    { ariaLabel: "Role", className: `${look} ${FIELD}` },
    ...ROLES.map((value) => element("option", { value, textContent: value, selected: value === chosen })),
  );

async function users() {
  const { users: listed } = await get(admin("users"));
  const name = field("text", "Username", { autocomplete: "off", autocapitalize: "none" });
  const password = field("password", "Password", { autocomplete: "new-password", minLength: 8 });
  const role = roleChoice("viewer");
  const create = element(
    "form",
    { className: "mb-6 flex flex-col gap-3 sm:flex-row" },
    name,
    password,
    role,
    element("button", { className: `shrink-0 ${PRIMARY}`, textContent: "Add user" }),
  );
  const update = (user, changes, done) =>
    act(async () => {
      await send("PATCH", admin(`users/${encodeURIComponent(user)}`), changes);
      await show();
    }, done);
  create.onsubmit = (event) => {
    event.preventDefault();
    act(async () => {
      await send("POST", admin("users"), { name: name.value.trim(), password: password.value, role: role.value });
      await show();
    }, "Added.");
  };
  const rows = listed.map((u) => {
    // Admins are changed only on the server's machine.
    const fixed = u.role === "admin";
    const choice = fixed ? null : roleChoice(u.role, "w-32!");
    if (choice) choice.onchange = () => update(u.name, { role: choice.value }, `${u.name} is now ${choice.value}.`);
    return [
      u.name,
      fixed ? badge("admin") : choice,
      u.disabled ? badge("rejected", "disabled") : "",
      u.created_at,
      fixed
        ? ""
        : element(
            "div",
            { className: "flex min-w-28 flex-wrap justify-end gap-2" },
            button("Set password…", async () => {
              const password = await ask(`New password for ${u.name}`, "password");
              if (password !== null) update(u.name, { password }, `Changed. ${u.name} is signed out.`);
            }),
            button(u.disabled ? "Enable" : "Disable", async () => {
              if (u.disabled) update(u.name, { disabled: false }, `${u.name} can sign in again.`);
              else if (await ask(`Disable ${u.name}? They are signed out at once.`))
                update(u.name, { disabled: true }, `${u.name} is disabled.`);
            }),
          ),
    ];
  });
  return [
    heading("Users"),
    create,
    table(["Username", "Role", "", "Added", ""], rows, "No users."),
    hint("Admin users are made and changed on the server’s machine, with the user command."),
  ];
}

async function account() {
  const old = field("password", "Present password", { autocomplete: "current-password" });
  const fresh = field("password", "New password", { autocomplete: "new-password", minLength: 8 });
  const again = field("password", "New password again", { autocomplete: "new-password", minLength: 8 });
  const form = element(
    "form",
    { className: `flex max-w-md flex-col gap-3 px-4 py-5 sm:p-6 ${CARD}` },
    element("h3", { className: "text-base font-semibold", textContent: "Change password" }),
    old,
    fresh,
    again,
    element("div", {}, element("button", { className: PRIMARY, textContent: "Change password" })),
  );
  form.onsubmit = (event) => {
    event.preventDefault();
    act(async () => {
      if (fresh.value !== again.value) throw new Error("The two new passwords are not the same.");
      await send("POST", "/api/v1/session/password", { old: old.value, new: fresh.value });
      form.reset();
    }, "Changed. Other places you were signed in are signed out.");
  };
  return [heading(me.user), form];
}

let wanted = "";

/** How what was to be sent went. */
function deliveryBadge(state) {
  const [kind, text] = { failed: ["failed", "not delivered"], waiting: ["queued", "sending"], sent: ["done", "delivered"] }[state] ?? [];
  return kind ? badge(kind, text) : null;
}

const badges = (...shown) => element("div", { className: "flex flex-wrap gap-1" }, ...shown);

/** How far a batch has come. */
function progress(b) {
  const ended = b.done + b.failed + b.cancelled;
  const text = `${b.done.toLocaleString()} of ${b.total.toLocaleString()}${b.failed ? `, ${b.failed.toLocaleString()} failed` : ""}`;
  return element(
    "div",
    { className: "min-w-32" },
    b.status === "running" ? element("progress", { max: b.total, value: ended, ariaLabel: "Records ended", className: "block h-2 w-full accent-indigo-600" }) : null,
    element("p", { textContent: text }),
  );
}

const PAGE = 20;

/** The batches, newest first, with what may be done to each. */
async function batches(which) {
  const query = new URLSearchParams({ limit: PAGE, offset: which.page * PAGE });
  if (which.search) query.set("search", which.search);
  if (which.status) query.set("status", which.status);
  const { batches: listed, more } = await get(`/api/v1/batches?${query}`);
  const change = (id, action) => act(async () => {
    await send("POST", `/api/v1/batches/${id}/${action}`);
    await show();
  });
  const why = async (b) => {
    const { errors } = await get(`/api/v1/batches/${b.id}`);
    const first = errors[0] && `First: record ${errors[0].record}. ${errors[0].failure.message ?? ""}`;
    return element("p", { className: "mt-1 max-w-64 text-xs", textContent: [b.failure, first].filter(Boolean).join(" ") });
  };
  const rows = await Promise.all(
    listed.map(async (b) => [
      code(b.id.slice(0, 8), b.id),
      `${b.template} ${b.version}`,
      badges(b.status === "done" && b.failed ? badge("pending", "some failed") : badge(b.status), deliveryBadge(b.delivery)),
      element("div", {}, progress(b), b.failed || b.failure ? await why(b) : null),
      when(b.created_at),
      actions(
        b.status === "done"
          ? button(b.output === "zip" ? "ZIP" : "PDF", () =>
              act(() => savePdf(`/api/v1/batches/${b.id}/output`, `${b.id}.${b.output === "zip" ? "zip" : "pdf"}`)),
            )
          : null,
        b.status === "running" ? button("Cancel", () => change(b.id, "cancel")) : null,
        b.status !== "running" && (b.status !== "done" || b.done < b.total) ? button("Retry", () => change(b.id, "retry")) : null,
      ),
    ]),
  );
  return {
    busy: listed.some((b) => b.status === "running"),
    nodes: [
      table(["Batch", "Template", "Status", "Records", "Made", ""], rows, which.search || which.status || which.page ? "No batch like that." : "No batches."),
      which.page || more
        ? element(
            "div",
            { className: "mt-3 flex items-center justify-end gap-3" },
            element("span", { className: HINT, textContent: `Page ${which.page + 1}` }),
            which.page ? button("Newer", () => which.turn(-1)) : null,
            more ? button("Older", () => which.turn(1)) : null,
          )
        : null,
    ].filter(Boolean),
  };
}

/** Where jobs and batches were sent, for those who may see it. */
async function deliveries() {
  if (!can("write", "admin")) return { busy: false, nodes: [] };
  const { deliveries: sent } = await get("/api/v1/deliveries");
  const rows = sent.map((d) => [
    code(d.source.slice(0, 8), d.source),
    d.kind,
    element("span", { className: "inline-block max-w-56 min-w-40 wrap-anywhere", textContent: d.to }),
    badge(d.status === "sent" ? "done" : d.status === "waiting" ? "queued" : d.status === "held" ? "cancelled" : d.status, d.status),
    d.message ?? "",
    d.status === "failed"
      ? actions(
          button("Send again", () => act(async () => {
            await send("POST", `/api/v1/deliveries/${d.id}/retry`);
            await show();
          })),
        )
      : "",
  ]);
  return {
    busy: sent.some((d) => d.status === "waiting"),
    nodes: [
      element("h2", { className: "mt-10 mb-4 text-base font-semibold", textContent: "Deliveries" }),
      table(["For", "By", "To", "Status", "Why", ""], rows, "Nothing has been sent."),
    ],
  };
}

const batchesWanted = { search: "", status: "", page: 0 };

async function jobs() {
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
  const single = async () => {
    const { jobs: listed } = await get(`/api/v1/jobs${wanted ? `?status=${wanted}` : ""}`);
    const rows = listed.map((j) => [
      code(j.id.slice(0, 8), j.id),
      `${j.template} ${j.version}`,
      element(
        "div",
        {},
        badges(badge(j.status), deliveryBadge(j.delivery)),
        j.attempts > 1 ? element("p", { className: "mt-1 text-xs whitespace-nowrap", textContent: `${j.attempts} attempts` }) : null,
      ),
      when(j.created_at),
      j.failure ? [j.failure.message, ...(j.failure.problems ?? [])].join(" ") : "",
      actions(
        j.status === "done" ? button("PDF", () => act(() => savePdf(`/api/v1/jobs/${j.id}/pdf`, `${j.id}.pdf`))) : null,
        j.status === "queued" || j.status === "running" ? button("Cancel", () => change(j.id, "cancel")) : null,
        j.status === "failed" || j.status === "cancelled" ? button("Retry", () => change(j.id, "retry")) : null,
      ),
    ]);
    return {
      busy: listed.some((j) => j.status === "queued" || j.status === "running"),
      nodes: [table(["Job", "Template", "Status", "Made", "Why it failed", ""], rows, "No jobs."), hint("The newest 200 are listed.")],
    };
  };
  // Kept apart from what is redrawn, so that typing is not interrupted.
  const search = element("input", { type: "search", value: batchesWanted.search, placeholder: "Template or id", ariaLabel: "Search batches", className: `w-48! ${FIELD}` });
  const state = element(
    "select",
    { ariaLabel: "Batch status", className: `w-40! ${FIELD}` },
    ...["", "running", "done", "failed", "cancelled"].map((value) =>
      element("option", { value, textContent: value || "Every status", selected: value === batchesWanted.status }),
    ),
  );
  const listed = await live(() => batches(batchesWanted));
  batchesWanted.turn = (by) => {
    batchesWanted.page = Math.max(0, batchesWanted.page + by);
    act(listed.refresh);
  };
  const narrow = () => {
    Object.assign(batchesWanted, { search: search.value.trim(), status: state.value, page: 0 });
    act(listed.refresh);
  };
  search.oninput = () => {
    clearTimeout(search.waiting);
    search.waiting = setTimeout(narrow, 300);
  };
  state.onchange = narrow;
  return [
    heading("Jobs", filter, button("Refresh", () => act(show))),
    await live(single),
    element(
      "div",
      { className: "mt-10 mb-4 flex flex-wrap items-center justify-between gap-3" },
      element("h2", { className: "text-base font-semibold", textContent: "Batches" }),
      element("div", { className: "flex flex-wrap gap-2" }, search, state),
    ),
    listed,
    await live(deliveries),
  ];
}

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

const two = (number) => String(number).padStart(2, "0");

/** Browsers still give some zones the names they had before. */
const RENAMED = {
  "America/Buenos_Aires": "America/Argentina/Buenos_Aires",
  "America/Godthab": "America/Nuuk",
  "Asia/Calcutta": "Asia/Kolkata",
  "Asia/Katmandu": "Asia/Kathmandu",
  "Asia/Rangoon": "Asia/Yangon",
  "Asia/Saigon": "Asia/Ho_Chi_Minh",
  "Atlantic/Faeroe": "Atlantic/Faroe",
  "Europe/Kiev": "Europe/Kyiv",
};
const currentName = (zone) => RENAMED[zone] ?? zone;

/** A cron line said in words, or the line itself where words would not be shorter. */
function inWords(cron) {
  const [minute, hour, date, month, week] = cron.trim().split(/\s+/);
  const number = (text) => /^\d+$/.test(text);
  if (month !== "*") return cron;
  const always = date === "*" && week === "*";
  const step = Number(/^\*\/(\d+)$/.exec(minute)?.[1]);
  if (step && 60 % step === 0 && hour === "*" && always) return `Every ${step} minutes`;
  if (!number(minute)) return cron;
  if (hour === "*" && always) return `Every hour, at ${two(minute)} minutes past`;
  if (!number(hour)) return cron;
  const at = `${two(hour)}:${two(minute)}`;
  if (always) return `Every day at ${at}`;
  if (date === "*") {
    if (week === "1-5") return `Monday to Friday at ${at}`;
    const days = week.split(",");
    if (days.every((d) => /^[0-7]$/.test(d))) return `${days.map((d) => `${DAYS[d % 7]}s`).join(" and ")} at ${at}`;
  }
  if (week === "*" && number(date)) return `Monthly on day ${date} at ${at}`;
  return cron;
}

/** What became of a run, or of the job or batch it made. */
function ending({ status, outcome, undelivered }) {
  const known = {
    done: ["done", "done"],
    partial: ["pending", "some failed"],
    failed: ["failed", "failed"],
    queued: ["queued", "waiting"],
    running: ["running", "running"],
    cancelled: ["cancelled", "cancelled"],
  };
  const [kind, text] =
    status === "failed" ? ["failed", "could not start"]
    : status === "skipped" ? ["cancelled", "skipped"]
    : status === "pending" ? ["queued", "due"]
    : (known[outcome] ?? ["cancelled", "sent"]);
  return element(
    "div",
    { className: "flex flex-wrap gap-1" },
    badge(kind, text),
    undelivered ? badge("failed", "not delivered") : null,
  );
}

const several = (text) => text.split(/[\s,;]+/).filter(Boolean);

function tick(textContent) {
  const box = element("input", { type: "checkbox", className: "size-4 accent-indigo-600" });
  return [box, element("label", { className: "flex items-center gap-2 text-sm" }, box, textContent)];
}

/** Says what this form would also offer, were it set up. */
function missing({ email, webhooks, signing }) {
  const named = [!email && "email", !webhooks && "webhooks", !signing && "signing"].filter(Boolean);
  if (!named.length) return null;
  const list = named.length > 1 ? `${named.slice(0, -1).join(", ")} and ${named.at(-1)}` : named[0];
  const many = named.length > 1 || named[0] === "webhooks";
  return hint(`${list[0].toUpperCase()}${list.slice(1)} ${many ? "appear" : "appears"} here once ${many ? "they are" : "it is"} set up under Settings or in config.toml.`);
}

/**
 * Who is sent what is made, and how it is protected and signed. Only what the
 * server is set up for is offered, and what is already asked for, so that
 * saving does not quietly drop it.
 */
function choices() {
  const emails = element("input", { placeholder: "Email to, parted by commas", ariaLabel: "Email to", className: FIELD });
  const hooks = element("input", { placeholder: "Webhook URL", ariaLabel: "Webhook URL", className: FIELD });
  const [each, eachLabel] = tick("Email each record its own PDF, to the address [batch] gives");
  const password = element("input", { type: "password", autocomplete: "new-password", placeholder: "Password to open the PDF", ariaLabel: "PDF password", className: `w-64! ${FIELD}` });
  const [noPrint, noPrintLabel] = tick("No printing");
  const [noCopy, noCopyLabel] = tick("No copying");
  const [sign, signLabel] = tick("Sign it");
  return {
    nodes: [
      element("div", { className: "grid gap-3 sm:grid-cols-2" }, emails, hooks),
      eachLabel,
      element("div", { className: "flex flex-wrap gap-3" }, password, noPrintLabel, noCopyLabel, signLabel),
      missing(me.features),
    ].filter(Boolean),
    /** `listed` is whether there are records with addresses of their own. */
    offer(listed) {
      const { email, webhooks, signing } = me.features;
      emails.hidden = !email && !emails.value;
      hooks.hidden = !webhooks && !hooks.value;
      signLabel.hidden = !signing && !sign.checked;
      eachLabel.hidden = !listed || (!email && !each.checked);
    },
    /** `extra` with what was chosen, keeping what there is no field for. */
    request(extra, batch) {
      const { deliver: kept, protect: held, sign: _, ...rest } = extra;
      const deliver = { ...kept, email: several(emails.value), webhooks: several(hooks.value), each: batch && each.checked };
      const protect = { ...held, password: password.value || undefined, print: !noPrint.checked, copy: !noCopy.checked };
      return {
        ...rest,
        ...(deliver.email.length || deliver.webhooks.length || deliver.each ? { deliver } : {}),
        ...(password.value || protect.owner_password || noPrint.checked || noCopy.checked ? { protect } : {}),
        ...(sign.checked ? { sign: true } : {}),
      };
    },
    /** Fills the fields from a request, and gives back what has none. */
    load({ deliver = {}, protect = {}, sign: signed = false, ...extra }) {
      sign.checked = signed;
      // Shown as dots; sent back as it is, the server keeps the one it has.
      password.value = protect.password ?? "";
      noPrint.checked = protect.print === false;
      noCopy.checked = protect.copy === false;
      emails.value = (deliver.email ?? []).join(", ");
      hooks.value = (deliver.webhooks ?? []).join(", ");
      each.checked = Boolean(deliver.each);
      if (protect.owner_password) extra.protect = { owner_password: protect.owner_password };
      if (deliver.subject) extra.deliver = { subject: deliver.subject };
      return extra;
    },
  };
}

/** The rows of a CSV file, whose parts are divided by commas, semicolons or tabs. */
function csv(text) {
  const source = text.replace(/^\uFEFF/, "");
  const header = source.split(/\r?\n/, 1)[0];
  const divider = header.includes(",") ? "," : header.includes(";") ? ";" : header.includes("\t") ? "\t" : ",";
  const rows = [];
  let row = [];
  let cell = "";
  let quoted = false;
  const end = () => {
    row.push(cell);
    cell = "";
  };
  for (let i = 0; i < source.length; i++) {
    const at = source[i];
    if (quoted) {
      if (at !== '"') cell += at;
      else if (source[i + 1] === '"') cell += source[++i];
      else quoted = false;
    } else if (at === '"' && !cell) quoted = true;
    else if (at === divider) end();
    else if (at === "\n" || at === "\r") {
      if (at === "\r" && source[i + 1] === "\n") i++;
      end();
      rows.push(row);
      row = [];
    } else cell += at;
  }
  if (quoted) throw new Error("The CSV file has a quote that is never closed.");
  if (cell || row.length) {
    end();
    rows.push(row);
  }
  return rows.filter((cells) => cells.some((one) => one.trim()));
}

/** `text` as a value of `type`, or a complaint naming `what`. */
function typed(type, text, what) {
  if (type === "number") {
    const number = Number(text.trim());
    if (!text.trim() || !Number.isFinite(number)) throw new Error(`${what} is not a number: ${text}`);
    return number;
  }
  if (type === "boolean") {
    const word = text.trim().toLowerCase();
    if (["true", "yes", "1"].includes(word)) return true;
    if (["false", "no", "0"].includes(word)) return false;
    throw new Error(`${what} is not yes or no: ${text}`);
  }
  return text;
}

/**
 * The records a CSV file gives. `name`, `email` and `password` are each
 * record's own; every other column is a parameter of the report, or else a
 * field of its data.
 */
function records(rows, asked, common) {
  const [header, ...body] = rows;
  if (!body?.length) throw new Error("The CSV file needs a row of column names and at least one more.");
  const columns = header.map((column) => column.trim());
  const twice = columns.find((column, i) => !column || columns.indexOf(column) !== i);
  if (twice !== undefined) throw new Error(twice ? `The column ${twice} is there twice.` : "A column has no name.");
  const own = ["name", "email", "password"];
  const types = Object.fromEntries(asked.params.map((p) => [p.name, p.type]));
  const unknown = asked.query ? columns.filter((column) => !own.includes(column) && !(column in types)) : [];
  if (unknown.length) throw new Error(`The report has no parameter of this name: ${unknown.join(", ")}.`);
  return body.map((cells, i) => {
    const line = `Row ${i + 2}`;
    if (cells.length > columns.length) throw new Error(`${line} has more parts than there are columns.`);
    const record = {};
    const values = {};
    columns.forEach((column, j) => {
      const text = cells[j] ?? "";
      if (column === "password" && !text) throw new Error(`${line} has no password; it would not be protected.`);
      if (!text) return;
      if (column === "name" || column === "password") record[column] = text;
      else if (column === "email") record.email = several(text);
      else {
        const sample = asked.example?.[column];
        const type = types[column] ?? (typeof sample === "number" ? "number" : typeof sample === "boolean" ? "boolean" : "text");
        values[column] = typed(type, text, `${line}, ${column}`);
      }
    });
    if (asked.query) record.params = values;
    else if (Object.keys(values).length || common) record.data = { ...common, ...values };
    return record;
  });
}

/** The field for one parameter, and how it is read. */
function parameter({ name, type, required, default: fallback }) {
  const usual = fallback === undefined ? "" : String(JSON.parse(fallback));
  let input;
  if (type === "boolean") {
    const unset = usual ? `As usual (${usual === "true" ? "yes" : "no"})` : "Not given";
    input = element("select", { ariaLabel: name, className: FIELD }, ...[["", unset], ["true", "Yes"], ["false", "No"]].map(([value, textContent]) => element("option", { value, textContent })));
  } else {
    input = element("input", { type: type === "number" || type === "date" ? type : "text", ariaLabel: name, className: FIELD, placeholder: usual });
    if (type === "number") input.step = "any";
  }
  const note = [required && !usual ? "required" : "", usual && type === "date" ? `usually ${usual}` : ""].filter(Boolean).join(", ");
  return {
    name,
    input,
    needed: required && !usual,
    node: element("label", { className: "block text-sm font-medium" }, name, note ? element("span", { className: "font-normal text-gray-500", textContent: ` (${note})` }) : null, input),
    value: () => (input.value === "" ? undefined : typed(type, input.value, name)),
  };
}

/** A report run once: one PDF, or many. */
async function run() {
  const { templates } = await get(admin("templates"));
  const ready = templates.filter((t) => t.active);
  if (!ready.length) return [heading("Run a report"), table([], [], "No template has a version in use.")];
  const select = (label, options) => element("select", { ariaLabel: label, className: FIELD }, ...options.map(([value, textContent]) => element("option", { value, textContent })));
  const template = select("Template", ready.map((t) => [t.name, t.name]));
  const mode = select("What to make", []);
  const output = select("Given as", [["zip", "A ZIP of PDFs"], ["merged", "One merged PDF"]]);
  const choose = choices();
  const fields = element("div", { className: "grid gap-3 sm:grid-cols-3" });
  const data = element("textarea", { rows: 6, ariaLabel: "Data", className: `font-mono ${FIELD}`, placeholder: "The report's data, as JSON" });
  const file = element("input", { type: "file", accept: ".csv,text/csv", ariaLabel: "CSV file", className: "text-sm" });
  const columns = element("p", { className: HINT });
  const table_of = element("div", { className: "flex flex-col gap-1" }, file, columns);
  const example = textButton("Fill in an example", () => (data.value = JSON.stringify(asked.example, null, 2)), `self-start ${LINK}`);
  const submit = element("button", { className: PRIMARY, textContent: "Run" });
  const result = element("div");
  let asked = null;
  let params = [];

  const offer = () => {
    const one = mode.value === "one";
    output.hidden = one;
    table_of.hidden = mode.value !== "csv";
    data.hidden = !asked || asked.query || !asked.example;
    example.hidden = data.hidden || !Object.keys(asked.example).length;
    // In a batch, each record may give what is left empty here.
    for (const p of params) p.input.required = p.needed && mode.value === "one";
    choose.offer(mode.value === "list" && Boolean(asked?.list?.email));
    const own = asked?.query ? params.map((p) => p.name) : Object.keys(asked?.example ?? {});
    columns.textContent = `One PDF for each row. name, email and password are each PDF's own${own.length ? `; the other columns: ${own.join(", ")}` : ""}.`;
  };
  const load = async () => {
    const chosen = template.value;
    const found = await get(`/api/v1/templates/${encodeURIComponent(chosen)}/inputs`);
    // Another may have been chosen meanwhile.
    if (template.value !== chosen) return;
    asked = found;
    params = asked.params.map(parameter);
    fields.replaceChildren(...params.map((p) => p.node));
    data.value = "";
    file.value = "";
    result.replaceChildren();
    const was = mode.value;
    mode.replaceChildren(
      ...[["one", "One PDF"], ["csv", "Many, from a CSV file"], ...(asked.list ? [["list", "Many, as the report lists them"]] : [])].map(([value, textContent]) => element("option", { value, textContent })),
    );
    if ([...mode.options].some((o) => o.value === was)) mode.value = was;
    offer();
  };
  template.onchange = () => {
    asked = null;
    act(load);
  };
  mode.onchange = offer;

  const follow = async (batch, id) => {
    const draw = async () => {
      const made = await get(`/api/v1/${batch ? "batches" : "jobs"}/${id}`);
      const busy = made.status === "queued" || made.status === "running";
      const why = batch
        ? [made.failure, made.errors?.[0] && `First: record ${made.errors[0].record}. ${made.errors[0].failure.message ?? ""}`].filter(Boolean).join(" ")
        : made.failure ? [made.failure.message, ...(made.failure.problems ?? [])].join(" ") : "";
      const zip = batch && made.output === "zip";
      return {
        busy,
        nodes: [
          element(
            "div",
            { className: `flex flex-wrap items-center gap-4 px-4 py-4 sm:px-6 ${CARD}` },
            batch && made.status === "done" && made.failed ? badge("pending", "some failed") : badge(made.status),
            batch ? progress(made) : null,
            why ? element("p", { className: "text-sm", textContent: why }) : null,
            made.status === "done"
              ? button(zip ? "Download ZIP" : "Download PDF", () =>
                  act(() => savePdf(`/api/v1/${batch ? "batches" : "jobs"}/${id}/${batch ? "output" : "pdf"}`, `${id}.${zip ? "zip" : "pdf"}`)),
                )
              : null,
            element("a", { href: "#jobs", className: LINK, textContent: "See it under Jobs" }),
          ),
        ],
      };
    };
    result.replaceChildren(await live(draw));
    result.scrollIntoView({ behavior: "smooth", block: "nearest" });
  };

  const form = element(
    "form",
    { className: `mb-6 flex flex-col gap-3 px-4 py-5 sm:p-6 ${CARD}` },
    element("div", { className: "grid gap-3 sm:grid-cols-3" }, template, mode, output),
    fields,
    data,
    example,
    table_of,
    ...choose.nodes,
    element("div", {}, submit),
  );
  form.onsubmit = (event) => {
    event.preventDefault();
    // Pressed twice, it would run twice.
    if (!asked || submit.disabled) return;
    submit.disabled = true;
    act(async () => {
      const batch = mode.value !== "one";
      const given = Object.fromEntries(params.map((p) => [p.name, p.value()]).filter(([, value]) => value !== undefined));
      const common = data.value.trim() && !data.hidden ? JSON.parse(data.value) : null;
      const request = choose.request({}, batch && mode.value === "list");
      request.template = template.value;
      if (asked.query) request.params = given;
      if (batch) request.output = output.value;
      if (mode.value === "csv") {
        if (!file.files[0]) throw new Error("Choose a CSV file.");
        request.records = records(csv(await file.files[0].text()), asked, common);
        const mailed = request.records.some((r) => r.email);
        if (mailed) request.deliver = { email: [], webhooks: [], ...request.deliver, each: true };
      } else if (common) request.data = common;
      const answer = await send("POST", `/api/v1/${batch ? "batches" : "jobs"}`, request);
      await follow(batch, answer.id);
    }, "Sent.").finally(() => (submit.disabled = false));
  };
  await load();
  return [heading("Run a report"), form, result];
}

/** The times that can be chosen without writing a cron line, and the line each gives. */
function timing() {
  const choice = (label, options) =>
    element(
      "select",
      { ariaLabel: label, className: `w-40! ${FIELD}` },
      ...options.map(([value, textContent]) => element("option", { value, textContent })),
    );
  const every = choice("How often", [["daily", "Every day"], ["weekly", "Every week"], ["monthly", "Every month"], ["cron", "Cron line"]]);
  const weekday = choice("Day of the week", DAYS.map((name, value) => [value, name]));
  weekday.value = "1";
  const day = element("input", { type: "number", min: 1, max: 28, value: 1, ariaLabel: "Day of the month", className: `w-24! ${FIELD}` });
  const time = element("input", { type: "time", value: "06:00", ariaLabel: "Time", className: `w-32! ${FIELD}` });
  const line = element("input", { placeholder: "0 6 * * 1", ariaLabel: "Cron line", className: `w-48! ${FIELD}` });
  const shown = () => {
    weekday.hidden = every.value !== "weekly";
    day.hidden = every.value !== "monthly";
    time.hidden = every.value === "cron";
    line.hidden = every.value !== "cron";
  };
  every.onchange = shown;
  shown();
  return {
    inputs: [every, weekday, day, time, line],
    cron() {
      if (every.value === "cron") return line.value;
      const [hour, minute] = time.value.split(":").map(Number);
      const on = every.value === "weekly" ? `* * ${weekday.value}` : every.value === "monthly" ? `${day.value} * *` : "* * *";
      return `${minute} ${hour} ${on}`;
    },
    set(cron) {
      const [minute, hour, date, month, week] = cron.split(/\s+/);
      const number = (text) => /^\d+$/.test(text);
      line.value = cron;
      every.value = "cron";
      if (number(minute) && number(hour) && month === "*") {
        if (date === "*" && week === "*") every.value = "daily";
        else if (date === "*" && /^[0-7]$/.test(week)) {
          every.value = "weekly";
          weekday.value = String(week % 7);
        } else if (week === "*" && number(date) && date <= 28) {
          every.value = "monthly";
          day.value = date;
        }
        if (every.value !== "cron") time.value = `${two(hour)}:${two(minute)}`;
      }
      shown();
    },
  };
}

/** What runs at set times, and the making and changing of it. */
async function schedules() {
  const { templates } = await get(admin("templates"));
  const change = (path, method, done) => act(async () => {
    await send(method, `/api/v1/schedules/${path}`);
    await show();
  }, done);

  const name = element("input", { placeholder: "Name, such as Monday sales", maxLength: 100, required: true, ariaLabel: "Name", className: FIELD });
  const template = element("select", { ariaLabel: "Template", className: FIELD }, ...templates.map((t) => element("option", { textContent: t.name })));
  const kind = element(
    "select",
    { ariaLabel: "What to make", className: FIELD },
    element("option", { value: "job", textContent: "One PDF" }),
    element("option", { value: "zip", textContent: "Batch: a ZIP" }),
    element("option", { value: "merged", textContent: "Batch: one merged PDF" }),
  );
  const times = timing();
  const here = currentName(Intl.DateTimeFormat().resolvedOptions().timeZone);
  const zone = element(
    "select",
    { ariaLabel: "Time zone", className: `w-56! ${FIELD}` },
    ...[...new Set(["UTC", ...[...Intl.supportedValuesOf("timeZone").map(currentName), here].sort()])].map((name) => element("option", { textContent: name })),
  );
  zone.value = here;
  const values = element("textarea", { rows: 3, ariaLabel: "Parameters or data", className: `font-mono ${FIELD}`, placeholder: '{ "params": { "month": "$last_month" } }' });
  const choose = choices();
  const submit = element("button", { className: PRIMARY, textContent: "Add schedule" });
  // The one being changed, if any, with what the form has no field for.
  let changing = null;
  const cancel = button("Cancel", () => act(show));
  cancel.hidden = true;
  const offer = () => choose.offer(kind.value !== "job");
  const row = (...children) => element("div", { className: "flex flex-wrap gap-3" }, ...children);
  const preview = element("button", { type: "button", className: SECONDARY, textContent: "Preview" });
  const form = element(
    "form",
    { className: `mb-6 flex flex-col gap-3 px-4 py-5 sm:p-6 ${CARD}` },
    element("div", { className: "grid gap-3 sm:grid-cols-3" }, name, template, kind),
    row(...times.inputs, zone),
    values,
    ...choose.nodes,
    element("div", { className: "flex gap-3" }, submit, preview, cancel),
  );
  kind.onchange = offer;
  offer();
  /** The schedule as the form has it. */
  const filledIn = () => {
    const extra = values.value.trim() ? JSON.parse(values.value) : {};
    const batch = kind.value !== "job";
    const request = { ...choose.request(extra, batch), template: template.value, ...(batch ? { output: kind.value } : {}) };
    return { name: name.value, cron: times.cron(), timezone: zone.value, [batch ? "batch" : "job"]: request };
  };
  preview.onclick = () => {
    let note = "";
    act(async () => {
      const body = filledIn();
      // Asked first for a batch, to say how many there would be.
      const found = body.batch ? await send("POST", "/api/v1/schedules/preview/records", body) : null;
      await savePdf("/api/v1/schedules/preview", "preview.pdf", JSON.stringify(body));
      note = found
        ? `The first of ${found.total.toLocaleString()} records${found.name ? `, ${found.name},` : ""} as of today. Nothing was sent.`
        : "As of today. Nothing was sent.";
    }).then(() => note && say(note));
  };
  form.onsubmit = (event) => {
    event.preventDefault();
    act(async () => {
      const body = filledIn();
      await send(changing ? "PUT" : "POST", `/api/v1/schedules${changing ? `/${changing}` : ""}`, body);
      await show();
    }, "Saved.");
  };
  const edit = (id) => act(async () => {
    const one = await get(`/api/v1/schedules/${id}`);
    const { template: chosen, output, ...rest } = one.request;
    const extra = choose.load(rest);
    changing = id;
    name.value = one.name;
    template.value = chosen;
    kind.value = one.kind === "batch" ? (output ?? "zip") : "job";
    offer();
    cancel.hidden = false;
    times.set(one.cron);
    // A name made through the API may not be among those listed here.
    if (![...zone.options].some((o) => o.value === one.timezone)) zone.append(element("option", { textContent: one.timezone }));
    zone.value = one.timezone;
    values.value = Object.keys(extra).length ? JSON.stringify(extra, null, 2) : "";
    submit.textContent = `Save ${one.name}`;
    form.scrollIntoView({ behavior: "smooth" });
  });
  const history = element("div");
  const runsOf = (s) => act(async () => {
    const { runs } = await get(`/api/v1/schedules/${s.id}`);
    const rows = runs.map((r) => [
      element("span", { className: "whitespace-nowrap", textContent: when(r.due, s.timezone) }),
      ending(r),
      r.message ?? "",
      r.made ? code(r.made.slice(0, 8), r.made) : "",
    ]);
    history.replaceChildren(
      element(
        "div",
        { className: "mt-10 mb-4 flex items-center justify-between gap-3" },
        element("h2", { className: "text-base font-semibold", textContent: `Runs of ${s.name}, in ${s.timezone}` }),
        textButton("Close", () => history.replaceChildren()),
      ),
      table(["Due", "Result", "Note", "Job or batch"], rows, "It has not run yet."),
    );
    history.scrollIntoView({ behavior: "smooth", block: "nearest" });
  });
  const draw = async () => {
    const { schedules: listed } = await get("/api/v1/schedules");
    const rows = await Promise.all(
      listed.map(async (s) => {
        let why = null;
        if (s.last === "failed") {
          const { runs } = await get(`/api/v1/schedules/${s.id}`);
          why = element("p", { className: "mt-1 max-w-48 text-xs", textContent: runs.find((r) => r.status === "failed")?.message ?? "" });
        }
        return [
          element(
            "div",
            { className: "min-w-40" },
            element("p", { textContent: s.name }),
            element("p", { className: "text-xs font-normal text-gray-500 dark:text-gray-400", textContent: inWords(s.cron), title: s.cron }),
            element("p", { className: "text-xs font-normal text-gray-500 dark:text-gray-400", textContent: s.timezone }),
          ),
          s.enabled
            ? element("span", { className: "whitespace-nowrap", textContent: s.next_run ? when(s.next_run, s.timezone) : "" })
            : element(
                "div",
                {},
                badge("cancelled", "paused"),
                s.paused ? element("p", { className: "mt-1 max-w-48 text-xs", textContent: s.paused }) : null,
              ),
          s.last ? element("div", {}, ending({ status: s.last, outcome: s.outcome, undelivered: s.undelivered }), why) : "",
          element(
            "div",
            { className: "ml-auto flex min-w-44 flex-wrap justify-end gap-x-3 gap-y-1 whitespace-nowrap" },
            textButton("Run now", () => change(`${s.id}/run`, "POST", "Sent. It appears under Jobs.")),
            textButton(s.enabled ? "Pause" : "Resume", () => change(`${s.id}/${s.enabled ? "pause" : "resume"}`, "POST")),
            textButton("History", () => runsOf(s)),
            textButton("Change", () => edit(s.id)),
            textButton("Delete", async () => {
              if (await ask(`Delete the schedule ${s.name}?`)) change(s.id, "DELETE", "Deleted.");
            }, "text-sm font-semibold text-red-600 hover:text-red-500 dark:text-red-400"),
          ),
        ];
      }),
    );
    return {
      busy: listed.some((s) => s.outcome === "queued" || s.outcome === "running"),
      nodes: [table(["Schedule", "Next run", "Last run", ""], rows, "Nothing is scheduled.")],
    };
  };
  return [
    heading("Schedules", button("Refresh", () => act(show))),
    templates.length ? form : null,
    await live(draw),
    history,
    hint('In parameters, "$date", "$yesterday", "$month" and "$last_month" are filled in for the day of each run.'),
  ];
}

/** What is set up for sending and signing, and a try of each way of sending. */
async function sending() {
  const about = await get(admin("delivery"));
  const line = (label, ok, detail, more = null) =>
    element(
      "div",
      { className: "flex flex-col gap-2 py-4" },
      element(
        "div",
        { className: "flex flex-wrap items-center gap-3" },
        element("span", { className: "text-sm font-semibold", textContent: label }),
        ok ? badge("done", "set up") : badge("cancelled", "not set up"),
        element("span", { className: "text-sm text-gray-500 wrap-anywhere dark:text-gray-400", textContent: detail }),
      ),
      more,
    );
  const trial = (kind, type, placeholder) => {
    const to = element("input", { type, placeholder, required: true, ariaLabel: placeholder, className: `sm:max-w-sm ${FIELD}` });
    const press = element("button", { className: SECONDARY, textContent: "Send a test" });
    const form = element("form", { className: "flex flex-wrap gap-2" }, to, press);
    form.onsubmit = (event) => {
      event.preventDefault();
      press.disabled = true;
      act(async () => {
        await send("POST", admin("delivery/test"), { [kind]: to.value });
      }, `Sent to ${to.value}. Check that it arrived.`).finally(() => (press.disabled = false));
    };
    return form;
  };
  const { email, webhooks, signing, setup, problems } = about;
  const until = signing && new Date(signing.until).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
  // What was set up here, and the button that changes it.
  const set = (name, fields) => {
    const { source, settings = {}, has_secret } = setup[name];
    const holder = element("div", { className: "flex flex-col gap-3" });
    const open = () => {
      const { inputs, body } = fields(settings, has_secret);
      const form = element(
        "form",
        { className: "grid max-w-xl gap-3" },
        ...inputs,
        element(
          "div",
          { className: "flex gap-2" },
          element("button", { className: PRIMARY, textContent: "Save" }),
          button("Cancel", () => holder.replaceChildren(buttons)),
        ),
      );
      form.onsubmit = (event) => {
        event.preventDefault();
        act(async () => {
          await send("PUT", admin(`delivery/${name}`), await body());
          await show();
        }, "Saved. Restart to use it.");
      };
      holder.replaceChildren(form);
    };
    const buttons = element(
      "div",
      { className: "flex flex-wrap items-center gap-3" },
      button(source === "page" ? "Change" : "Set up here", open),
      source === "page"
        ? textButton("Remove", async () => {
            if (!(await ask(`Remove what was set up here for ${name}? config.toml applies again after a restart.`))) return;
            act(async () => {
              await send("DELETE", admin(`delivery/${name}`));
              await show();
            }, "Removed. Restart to apply.");
          }, "text-sm font-semibold text-red-600 hover:text-red-500 dark:text-red-400")
        : null,
      element("span", {
        className: "text-sm text-gray-500 dark:text-gray-400",
        textContent: source === "page" ? "Set up here." : source === "file" ? "Set in config.toml. What is set up here takes its place." : "",
      }),
    );
    holder.append(buttons);
    return holder;
  };
  const list = (input) => input.value.split(/[\s,;]+/).filter(Boolean);
  const secret = (kept) => element("input", { type: "password", className: FIELD, autocomplete: "new-password", placeholder: kept ? "Kept. Type to replace it." : "" });
  const emailFields = (now, kept) => {
    const host = written(now.host, { required: true });
    const port = written(now.port, { type: "number", min: 1, max: 65535, placeholder: "Usual port" });
    const security = choice("Security", { starttls: "STARTTLS", tls: "TLS", none: "Not encrypted" }, now.security ?? "starttls");
    const username = written(now.username, { autocomplete: "off" });
    const password = secret(kept);
    const from = written(now.from, { required: true, placeholder: "Reports <reports@example.com>" });
    const domains = written((now.domains ?? []).join(", "), { placeholder: "example.com, or * for any" });
    return {
      inputs: [
        labelled("Mail server", host),
        labelled("Port", port),
        labelled("Security", security),
        labelled("Username", username),
        labelled("Password", password),
        labelled("From", from),
        labelled("Domains mail may go to", domains),
      ],
      body: () => ({
        host: host.value.trim(),
        port: port.value ? Number(port.value) : null,
        security: security.value,
        username: username.value.trim(),
        password: password.value,
        from: from.value.trim(),
        domains: list(domains),
        attach_bytes: now.attach_bytes ?? null,
      }),
    };
  };
  const webhookFields = (now, kept) => {
    const hosts = written((now.hosts ?? []).join(", "), { placeholder: "hooks.example.com, or * for any over https" });
    const shared = secret(kept);
    shared.required = !kept;
    return {
      inputs: [labelled("Hosts that may be told", hosts), labelled("Signing secret, 16 characters or more", shared)],
      body: () => ({ hosts: list(hosts), secret: shared.value }),
    };
  };
  const signingFields = (now, kept) => {
    const pem = (required) => element("input", { type: "file", accept: ".pem,.crt,.cer,.key", required, className: "block w-full text-sm" });
    const certificate = pem(!now.certificate);
    const key = pem(!kept);
    const reason = written(now.reason, { placeholder: "Shown beside the signature" });
    const read = async (input, before) => (input.files[0] ? input.files[0].text() : before);
    return {
      inputs: [
        labelled(now.certificate ? "Certificate (PEM). Kept unless replaced." : "Certificate (PEM), then any that vouch for it", certificate),
        labelled(kept ? "Private key (PEM). Kept unless replaced." : "Private key (PEM, not encrypted)", key),
        labelled("Reason", reason),
      ],
      body: async () => ({
        certificate: await read(certificate, now.certificate),
        key: await read(key, ""),
        reason: reason.value.trim(),
      }),
    };
  };
  const why = (name) => (problems[name] ? element("p", { className: "text-sm font-medium text-red-600 dark:text-red-400", textContent: `Not in use: ${problems[name]}` }) : null);
  const more = (name, fields, ...extra) => element("div", { className: "flex flex-col gap-3" }, why(name), ...extra, set(name, fields));
  return [
    element("h2", { className: "mt-10 mb-4 text-base font-semibold", textContent: "Sending and signing" }),
    about.restart_needed ? element("p", { className: ALERT.warning, textContent: "Restart the server to use what was changed." }) : null,
    element(
      "div",
      { className: `divide-y divide-gray-200 px-4 sm:px-6 dark:divide-white/10 ${CARD}` },
      line("Email", email, email ? `${email.from} through ${email.through}. To: ${email.domains.join(", ") || "no domain is allowed"}.` : "", more("email", emailFields, email && trial("email", "email", "Address to send a test to"))),
      line("Webhooks", webhooks, webhooks ? `To: ${webhooks.hosts.join(", ") || "no host is allowed"}.` : "", more("webhooks", webhookFields, webhooks && trial("webhook", "url", "URL to send a test to"))),
      line("Signing", signing && !signing.unusable, signing ? `${signing.name}, until ${until}. ${signing.unusable ?? ""}` : "", more("signing", signingFields)),
    ),
    hint("Passwords and keys are stored encrypted and are not shown again. Use HTTPS when entering them from another machine."),
  ];
}

async function settings() {
  const [shown, automatic] = await Promise.all([get(admin("settings")), get(admin("auto-approve"))]);
  const accepting = element("input", { type: "checkbox", checked: automatic.server, className: "size-4 accent-indigo-600" });
  accepting.onchange = () => setAutoApprove(null, accepting.checked);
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
    element(
      "div",
      { className: `mb-6 px-4 py-5 sm:p-6 ${CARD}` },
      element("label", { className: "flex items-center gap-2 text-sm font-semibold" }, accepting, "Approve published versions automatically"),
      element("p", {
        className: "mt-2 text-sm text-gray-500 dark:text-gray-400",
        textContent: "For every report without its own setting. It takes effect at once.",
      }),
    ),
    form,
    hint(
      `Listening on ${shown.listen}. Data in ${shown.data_dir}. PDFs of jobs in ${shown.storage === "s3" ? "S3" : "the data folder"}. Connections: ${shown.connections.join(", ") || "none"}. These are set in config.toml.`,
    ),
    ...(await sending()),
  ];
}

const KINDS = {
  json: "JSON",
  csv: "CSV",
  rest: "REST (web address)",
  postgres: "PostgreSQL",
  mysql: "MySQL / MariaDB",
  sqlserver: "SQL Server",
  oracle: "Oracle",
  sqlite: "SQLite",
  mongodb: "MongoDB",
};
const PORTS = { postgres: 5432, mysql: 3306, sqlserver: 1433, oracle: 1521, mongodb: 27017 };
const AUTH = { none: "No sign-in", basic: "User and password", bearer: "Bearer token", header: "Key in a header" };

const choice = (label, options, chosen) =>
  element(
    "select",
    { ariaLabel: label, className: FIELD },
    ...Object.entries(options).map(([value, textContent]) => element("option", { value, textContent, selected: value === chosen })),
  );

const labelled = (label, control) =>
  element("label", { className: "block text-sm font-medium" }, label, element("div", { className: "mt-1" }, control));

const written = (value = "", more = {}) =>
  element("input", { type: "text", value, autocapitalize: "none", spellcheck: false, autocomplete: "off", className: FIELD, ...more });

const ticked = (label, checked) => {
  const box = element("input", { type: "checkbox", checked, className: "size-4 accent-indigo-600" });
  return [box, element("label", { className: "flex items-center gap-2 text-sm font-medium" }, box, label)];
};

const lines = (value = "", rows = 3) =>
  element("textarea", { value, rows, spellcheck: false, autocapitalize: "none", className: `font-mono ${FIELD}` });

/** The fields of one kind of connection, and how to read them back. */
function sourceFields(source) {
  if (source.type === "json") {
    const path = written(source.path, { placeholder: "sales.json" });
    const text = lines(source.text, 5);
    return [[labelled("File in connection-files", path), labelled("Or the JSON itself", text)], () => ({ type: "json", path: path.value.trim(), text: text.value })];
  }
  if (source.type === "csv") {
    const path = written(source.path, { placeholder: "sales.csv", required: true });
    const delimiter = written(source.delimiter ?? ",", { maxLength: 2 });
    const [header, headerLabel] = ticked("The first row names the columns", source.header ?? true);
    const [numbers, numbersLabel] = ticked("Read plain numbers as numbers", source.numbers ?? true);
    return [
      [labelled("File in connection-files", path), labelled("Separator", delimiter), headerLabel, numbersLabel],
      () => ({ type: "csv", path: path.value.trim(), delimiter: delimiter.value, header: header.checked, numbers: numbers.checked }),
    ];
  }
  if (source.type === "rest") {
    const url = written(source.url ?? "https://", { required: true });
    const method = choice("Method", { GET: "GET", POST: "POST" }, source.method ?? "GET");
    const kind = choice("Sign in", AUTH, source.auth?.kind ?? "none");
    const who = written(source.auth?.user ?? source.auth?.name ?? "");
    const headers = lines(Object.entries(source.headers ?? {}).map(([name, value]) => `${name}: ${value}`).join("\n"), 2);
    const body = lines(source.body ?? "", 2);
    const records = written(source.records, { placeholder: "data.items (optional)" });
    return [
      [
        labelled("Address", url),
        labelled("Method", method),
        labelled("Sign in", kind),
        labelled("User, or the key’s header name", who),
        labelled("Headers, one per line (not for secrets)", headers),
        labelled("Body of a POST (JSON)", body),
        labelled("Rows are at", records),
      ],
      () => ({
        type: "rest",
        url: url.value.trim(),
        method: method.value,
        headers: Object.fromEntries(
          headers.value
            .split("\n")
            .filter((line) => line.includes(":"))
            .map((line) => [line.slice(0, line.indexOf(":")).trim(), line.slice(line.indexOf(":") + 1).trim()]),
        ),
        auth:
          kind.value === "basic" ? { kind: "basic", user: who.value } : kind.value === "header" ? { kind: "header", name: who.value } : { kind: kind.value },
        body: body.value,
        records: records.value.trim(),
      }),
    ];
  }
  if (source.type === "sqlite") {
    const path = written(source.path, { placeholder: "sales.db", required: true });
    return [[labelled("File in connection-files", path)], () => ({ type: "sqlite", path: path.value.trim() })];
  }
  const mongo = source.type === "mongodb";
  const oracle = source.type === "oracle";
  const host = written(source.host ?? "localhost", { required: true });
  const port = written(source.port || PORTS[source.type], { type: "number", min: 1, max: 65535, required: true });
  const database = written(source.database, { required: true });
  const user = written(source.user, mongo ? { placeholder: "empty if it asks for no sign-in" } : { required: true });
  const [tls, tlsLabel] = ticked(`Encrypt and check the server’s certificate${oracle ? " (TCPS, usually port 2484)" : ""}`, source.tls ?? !oracle);
  const ca = written(source.ca_file, { placeholder: oracle ? "a wallet’s ewallet.pem (optional)" : "optional" });
  const known = written(source.auth_source, { placeholder: "admin" });
  const [srv, srvLabel] = ticked("The host names a cluster’s address records (mongodb+srv)", source.srv ?? false);
  const warning = {
    sqlserver: "SQL Server has no read-only transaction. Reports are rolled back, but give a login that can only read.",
    mongodb: "Give a user with the read role. Stages that write are refused.",
    oracle: "Reports are read in a read-only transaction. Still give a user that can only read.",
  }[source.type];
  return [
    [
      labelled("Host", host),
      ...(mongo ? [srvLabel] : []),
      labelled("Port", port),
      labelled(oracle ? "Service name" : "Database", database),
      labelled("User", user),
      ...(mongo ? [labelled("User is known to", known)] : []),
      tlsLabel,
      labelled("Certificate file in connection-files", ca),
      ...(warning ? [element("p", { className: "text-sm text-amber-700 dark:text-amber-400", textContent: warning })] : []),
    ],
    () => ({
      type: source.type,
      host: host.value.trim(),
      port: Number(port.value),
      database: database.value.trim(),
      user: user.value,
      tls: tls.checked,
      ca_file: ca.value.trim(),
      ...(mongo ? { auth_source: known.value.trim(), srv: srv.checked } : {}),
    }),
  ];
}

const connectionPath = (name) => admin(`connections/${encodeURIComponent(name)}`);

async function connections() {
  const { connections: listed } = await get(admin("connections"));
  const editor = element("form", { className: `mb-6 space-y-4 px-4 py-5 sm:p-6 ${CARD}`, hidden: true });

  const edit = (saved) => {
    const name = written(saved?.name, { placeholder: "billing", required: true, readOnly: Boolean(saved) });
    const type = choice("Type", KINDS, saved?.source.type ?? "postgres");
    const secret = written("", { type: "password", autocomplete: "new-password", placeholder: saved?.has_secret ? "kept unless typed" : "" });
    const fields = element("div", { className: "space-y-4" });
    let read;
    const draw = () => {
      const [made, reader] = sourceFields(saved?.source.type === type.value ? saved.source : { type: type.value });
      fields.replaceChildren(...made);
      read = reader;
    };
    type.onchange = draw;
    draw();
    const given = () => ({ source: read(), secret: secret.value || null });
    editor.replaceChildren(
      element("p", { className: "text-base font-semibold", textContent: saved ? `Change ${saved.name}` : "New connection" }),
      labelled("Name", name),
      labelled("Type", type),
      fields,
      labelled("Password, token or key", secret),
      element(
        "div",
        { className: "flex flex-wrap gap-2" },
        element("button", { className: PRIMARY, textContent: "Save" }),
        button("Test", () => act(() => send("POST", `${connectionPath(name.value.trim())}/test`, given()), "The connection works.")),
        button("Cancel", () => (editor.hidden = true)),
      ),
    );
    editor.onsubmit = (event) => {
      event.preventDefault();
      act(async () => {
        await send("PUT", connectionPath(name.value.trim()), given());
        await show();
      }, "Saved.");
    };
    editor.hidden = false;
  };

  const rows = listed.map((c) => [
    c.name,
    c.source ? KINDS[c.source.type] : "PostgreSQL",
    c.from === "settings" ? "config.toml" : "added here",
    c.has_secret ? "yes" : "no",
    actions(
      button("Test", () => act(() => send("POST", `${connectionPath(c.name)}/test`, {}), `${c.name} works.`)),
      ...(c.from === "settings"
        ? []
        : [
            button("Change", () => edit(c)),
            button("Delete", async () => {
              if (await ask(`Delete the connection ${c.name}? Reports that name it stop working.`))
                act(async () => {
                  await send("DELETE", connectionPath(c.name));
                  await show();
                }, "Deleted.");
            }),
          ]),
    ),
  ]);
  return [
    heading("Connections", button("New connection", () => edit(null), PRIMARY)),
    editor,
    table(["Name", "Type", "Set in", "Password", ""], rows, "There are no connections."),
    hint("A report names one of these. Nothing a report file says about a connection is used here."),
  ];
}

/** Publishes a report file that Studio saved. */
function uploadForm() {
  const file = element("input", { type: "file", accept: ".tsreport,.zip", required: true, ariaLabel: "Report file", className: "text-sm" });
  const name = written("", { placeholder: "Report name, such as gst-invoice", required: true, className: `sm:max-w-xs ${FIELD}` });
  const version = written("", { placeholder: "Version", required: true, className: `sm:max-w-32 ${FIELD}` });
  const [draft, draftLabel] = ticked("Draft", false);
  file.onchange = () => {
    if (!name.value && file.files[0]) name.value = file.files[0].name.replace(/\.[^.]+$/, "").replace(/[^A-Za-z0-9_-]+/g, "-");
  };
  const form = element(
    "form",
    { className: `mb-6 flex flex-col gap-3 px-4 py-5 sm:p-6 ${CARD}` },
    element("p", { className: "text-base font-semibold", textContent: "Upload a report file" }),
    file,
    element("div", { className: "flex flex-col gap-3 sm:flex-row sm:items-center" }, name, version, draftLabel),
    element("div", {}, element("button", { className: PRIMARY, textContent: "Upload" })),
  );
  form.onsubmit = (event) => {
    event.preventDefault();
    act(async () => {
      const path = `/api/v1/templates/${encodeURIComponent(name.value.trim())}/versions/${encodeURIComponent(version.value.trim())}`;
      const answer = await upload(draft.checked ? `${path}?draft=true` : path, file.files[0]);
      await show();
      say(answer.state === "pending" ? "Uploaded. It now waits to be approved." : "Uploaded.");
    });
  };
  return form;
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

const pages = { overview, templates, approvals, connections, keys, users, run, jobs, schedules, settings, account };
let showing = 0;

/** Shows the links to what may be done, and gives the pages they lead to. */
function offered() {
  const open = [];
  for (const link of nav.querySelectorAll("a")) {
    const needs = link.dataset.needs.split(" ");
    link.hidden = needs[0] === "user" ? !me.user : !can(...needs);
    // The class that lays a link out would otherwise show it.
    link.classList.toggle("hidden!", link.hidden);
    if (!link.hidden) open.push(link.hash.slice(1));
  }
  return open;
}

async function show() {
  if (!key) return;
  const turn = ++showing;
  // Asked each time, so that a changed role shows.
  me = await get("/api/v1/session");
  const open = offered();
  const [page, name, version] = location.hash.slice(1).split("/").map(decodeURIComponent);
  const current = open.includes(page) ? page : (open[0] ?? "account");
  for (const link of nav.querySelectorAll("a")) link.toggleAttribute("aria-current", link.hash === `#${current}`);
  // The menu is one line on a narrow window.
  nav.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  const one = current === "templates" && name;
  const content = await (!one ? pages[current]() : version ? review(name, version) : template(name));
  // A slower page asked for earlier must not take the place of this one.
  if (turn !== showing) return;
  view.replaceChildren(...content.filter(Boolean));
  const pending = can("approve") ? (await get(admin("pending"))).pending : [];
  const waiting = document.getElementById("waiting");
  waiting.textContent = String(pending.length);
  waiting.hidden = !pending.length;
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
  me = await get("/api/v1/session");
  if (app) {
    localStorage.setItem(SERVERS, JSON.stringify([server, ...known().filter((s) => s !== server)].slice(0, 20)));
    offerServers();
  } else {
    sessionStorage.setItem(KEY, key);
  }
  document.getElementById("where").textContent = [me.user, app && server].filter(Boolean).join(" on ");
  signInPage.hidden = true;
  side.hidden = false;
  await show();
}

let withKey = false;

document.getElementById("other-way").onclick = (event) => {
  withKey = !withKey;
  event.target.textContent = withKey ? "Use a username instead" : "Use a key instead";
  for (const [id, on] of [["by-key", withKey], ["by-password", !withKey]]) {
    const part = document.getElementById(id);
    part.hidden = !on;
    for (const input of part.querySelectorAll("input")) input.required = on;
  }
};

signIn.onsubmit = (event) => {
  event.preventDefault();
  const typed = (id) => {
    const input = document.getElementById(id);
    const value = input.value;
    if (input.type === "password") input.value = "";
    return value;
  };
  server = document.getElementById("server").value.trim().replace(/\/+$/, "");
  act(async () => {
    if (withKey) {
      key = typed("key").trim();
    } else {
      key = "";
      const body = { user: typed("user").trim(), password: typed("password") };
      key = (await send("POST", "/api/v1/session", body)).token;
    }
    await enter();
  });
};
for (const id of ["sign-out", "sign-out-wide"]) {
  document.getElementById(id).onclick = () => {
    // The server ends a user's sign-in; a key stays as it is.
    if (key.startsWith("ss_")) request("DELETE", "/api/v1/session").catch(() => {});
    signOut();
    say("");
  };
}
window.onhashchange = () => act(show);

/** What the app says of a server on this computer, above signing in. */
async function thisComputer() {
  const holder = document.getElementById("this-computer");
  const here = await app.invoke("this_computer");
  holder.hidden = !here;
  if (!here) return;
  const installed = [here.system, here.user].filter((s) => s.installed);
  holder.replaceChildren(
    element(
      "div",
      { className: `space-y-4 px-6 py-5 sm:px-10 ${CARD}` },
      element("h2", { className: "text-base font-semibold", textContent: "This computer" }),
      ...(installed.length ? installed.map((service) => installedHere(service, here.version)) : installHere()),
    ),
  );
}

/** Installs, starts or stops the server here, then shows how it stands. */
async function changeService(more, done) {
  const buttons = document.querySelectorAll("#this-computer button");
  for (const one of buttons) one.disabled = true;
  await act(async () => {
    say("Working…");
    try {
      await app.invoke("change_service", more);
      await done?.();
    } finally {
      await thisComputer();
    }
  });
}

function installedHere(service, version) {
  const { scope, running, address } = service;
  const whose = scope === "system" ? "for the whole computer" : "while you are signed in";
  const to = (action, label) => button(label, () => changeService({ action, scope }));
  return element(
    "div",
    { className: "space-y-3" },
    element(
      "p",
      { className: "flex flex-wrap items-center gap-2 text-sm/6" },
      badge(running ? "done" : "stopped", running ? "Running" : "Stopped"),
      element("span", { textContent: `Version ${service.version ?? "unknown"}, ${whose}` }),
    ),
    address ? element("p", { className: "text-sm/6 wrap-anywhere text-gray-500 dark:text-gray-400", textContent: address }) : null,
    element(
      "div",
      { className: "flex flex-wrap gap-2" },
      running && address
        ? button("Use this server", () => {
            document.getElementById("server").value = address;
            warn();
            document.getElementById("user").focus();
          }, PRIMARY)
        : to("start", "Start"),
      running ? to("restart", "Restart") : null,
      running ? to("stop", "Stop") : null,
      service.version && service.version !== version
        ? button(`Install version ${version}`, () => changeService({ action: "install", scope }))
        : null,
      button("Uninstall", async () => {
        if (await ask("Uninstall the server from this computer? Its templates, users and settings are kept."))
          await changeService({ action: "uninstall", scope });
      }),
    ),
  );
}

function installHere() {
  const choice = (value, text, checked = false) =>
    element(
      "label",
      { className: "flex items-center gap-3 text-sm/6" },
      element("input", { type: "radio", name: "runs", value, checked, className: "size-4 accent-indigo-600" }),
      element("span", { textContent: text }),
    );
  const runs = element(
    "fieldset",
    { className: "space-y-2" },
    element("legend", { className: "mb-2 text-sm/6 font-medium", textContent: "Runs" }),
    choice("system", "For the whole computer, from start-up", true),
    choice("user", "Only while I am signed in"),
  );
  const port = field("number", "Port", { value: "8080", min: 1, max: 65535, className: FIELD });
  const name = field("text", "Admin username", { autocomplete: "off", autocapitalize: "none", spellcheck: false, className: FIELD });
  const password = field("password", "Admin password", { autocomplete: "new-password", minLength: 8, className: FIELD });
  const form = element(
    "form",
    { className: "space-y-3" },
    runs,
    port,
    name,
    password,
    element("button", { className: `w-full ${PRIMARY}`, textContent: "Install" }),
  );
  form.onsubmit = (event) => {
    event.preventDefault();
    const scope = runs.querySelector("input:checked").value;
    const listen = `127.0.0.1:${port.value}`;
    const [admin, secret] = [name.value.trim(), password.value];
    password.value = "";
    changeService({ action: "install", scope, listen, admin, password: secret }, async () => {
      // Signed in to what was just installed. An install over kept data may
      // have left the address or the user's password as they were.
      const { system, user } = await app.invoke("this_computer");
      server = (scope === "system" ? system : user).address;
      key = "";
      key = (await send("POST", "/api/v1/session", { user: admin, password: secret })).token;
      withKey = false;
      await enter();
    });
  };
  const open = button("Install a server here", () => open.replaceWith(form), `w-full ${SECONDARY}`);
  return [element("p", { className: "text-sm/6 text-gray-500 dark:text-gray-400", textContent: "No server is installed here." }), open];
}

if (app) {
  for (const part of document.querySelectorAll(".app-only")) part.hidden = false;
  const address = document.getElementById("server");
  address.required = true;
  address.oninput = warn;
  offerServers();
  act(thisComputer);
}
if (key) act(enter);
else signOut();
