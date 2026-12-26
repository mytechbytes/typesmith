# Phase 8: Server MVP

TypeSmith Server renders report templates with the same engine as Studio. It is
a console program for a Linux server; it needs no screen and no web portal.

Done when, on a clean install, a template can be published, rolled back and
rendered, the server PDF matches Studio's, and no accepted job is lost on
restart.

## Parts

| Part | What it delivers |
| --- | --- |
| 1. Render service | `serve` and `render`; a template folder and JSON data to PDF, with time and size limits |
| 2. Templates and versions | SQLite (WAL), drafts, published versions that never change, history, tags, active version, rollback |
| 3. API keys | Keys that publish and keys that only render; only a hash is stored |
| 4. SQL reports | Connections held on the server, `report.toml` and query files, bound parameters, read-only access, one snapshot |
| 5. Publish from Studio | Server settings, Publish dialog, example request, preview of data from the server's queries |
| 6. Background jobs | Persistent queue, status, retries, cancel, failed jobs, recovery after restart |
| 7. Storage and deployment | Local or S3-compatible storage, retention, backup and restore, `systemd`, optional Docker, logs and metrics |

Data sources other than SQL databases, scheduling, email, batch and the web
portal come in later phases. Users and roles came early: see
[approvals and users](approvals-and-users.md).

## Decisions

- `axum` and `tokio` for HTTP; `rusqlite` with SQLite built in, from part 2.
- Rendering runs in worker processes, because a template is code and a runaway
  one has to be stopped without taking the server with it.
- Fonts and packages travel with each template. The server uses no fonts of the
  computer and downloads nothing while rendering.
- Publishing works over HTTP and from the command line.
- Settings will be one `config.toml`; passwords come from the environment or a
  file only the service can read. Logs go to standard output.
- Server and Studio output are compared by page layout, not by file bytes.

Part 4 supports PostgreSQL.

## Part 1: render service

A template is a folder:

```text
templates/
  gst-invoice/
    report.typ           the document, as Studio saves it
    report.schema.json   optional, the schema of its data
    fonts/               optional
    packages/            optional, as namespace/name/version
```

The data goes to the file the document names (`report.data.json` and
`report.schema.json` here). A copy of that file in the folder is a sample and is
never used.

```sh
typesmith-server render ./templates/gst-invoice --data data.json -o invoice.pdf
```

`serve` renders published templates, described in part 2.

`POST /api/v1/render` takes `{"template": "gst-invoice", "data": { … }}` and
returns the PDF. A refusal is `{"error": …, "message": …, "problems": […]}`:

| Status | `error` | Cause |
| --- | --- | --- |
| 400 | `bad_request`, `bad_data` | The request or the data is wrong |
| 401 | `unauthorized` | No key, or one that is not in force (part 3) |
| 404 | `unknown_template`, `no_data` | No template of that name, or a one-row query found nothing |
| 413 | `too_large` | The request or the PDF is over its limit |
| 422 | `template_error` | The template cannot be laid out |
| 500 | `internal` | A worker failed |
| 502 | `database` | The database could not be asked; the log says why |
| 503 | `busy` | No worker became free in time |
| 504 | `timeout` | The render took too long |

Defaults, each with an option of `serve`: listen on `127.0.0.1:8080`, one worker
for each processor, 30 seconds, 5 MB of request and 50 MB of PDF.

Limits of this part:

- The server listens only to its own computer unless told otherwise.
- A worker's memory is not limited.
- A package has to be copied into the template by hand until publishing does it.

### Checked

Automated tests run the built program: rendering over HTTP and from the command
line, the sample file being ignored, each refusal except `busy` and `internal`,
a render stopped for taking too long, and the GST invoice laid out the same as
in Studio, page for page. That comparison uses bundled fonts; a document that
uses a font of the computer needs it in `fonts/`.

Measured on an 8-processor Apple Silicon Mac with a release build, every request
with different data, over HTTP on the same machine:

| Invoice | One render (median) | 4 workers | 8 workers |
| --- | --- | --- | --- |
| 4 items | 14 ms | 239 a second | 338 a second |
| 30 items | 38 ms | 98 a second | 121 a second |

The targets are under 200 ms for a two-page invoice and 50 renders a second on
four cores. Four workers on this Mac are not the same as a four-core server, so
they still need measuring on one. The program is 59 MB.

Not yet run on Linux.

## Part 2: templates and versions

```sh
typesmith-server template publish ./gst-invoice --version 1.0.0
typesmith-server template publish ./gst-invoice --version 1.1.0 --draft
typesmith-server template list
typesmith-server template history gst-invoice
typesmith-server template activate gst-invoice 1.0.0
typesmith-server template rollback gst-invoice
typesmith-server template tag gst-invoice 1.0.0 approved
typesmith-server serve
```

Publishing copies the folder into the data folder, leaving out the sample data
file and hidden files; links are refused. The template takes the folder's name
unless `--name` gives another.

- A published version is never changed, and its number cannot be used again. It
  becomes the active one.
- A draft can be published over, is never active, and is rendered only when its
  version is asked for.
- `rollback` goes back to the version that was active before, or to the one
  named.
- A tag is a label on one version. Requests cannot ask for a tag.

A request may add `"version": "1.0.0"`; without it the active version renders.
The answer says which in `X-Template-Version`. A running server sees what is
published at once.

SQLite (WAL) in the data folder records versions, tags and which was active.
Versions are not checked to lay out when published, and there is no command to
remove one.

### Settings

`config.toml` in the current folder is read if it is there, or the file that
`--config` names. An option takes the place of the same setting. A relative
`data_dir` in the file starts from the file's folder.

```toml
data_dir = "typesmith-data"   # --data-dir
listen = "127.0.0.1:8080"     # --listen
workers = 4                   # default: one for each processor
timeout_seconds = 30
max_request_bytes = 5000000
max_pdf_bytes = 50000000
```

### Checked

Automated tests of publishing, drafts, rollback, activation, tags, names that
try to leave the data folder, hidden and sample files staying behind, settings
from the file and from options, and a running server following what is
published. The speed figures above have not been measured again. Not yet run on
Linux or Windows.

## Part 3: API keys

There are also users with password sign-in. Keys now carry permissions, and publishing over HTTP waits for approval: see
[approval, users and permissions](approvals-and-users.md). Where this document
says a render key, read a key with read permission; a publish key has read and
write.

```sh
typesmith-server key create --name billing
typesmith-server key create --publish
typesmith-server key list
typesmith-server key revoke 1a2b3c4d
```

Every request needs a key, sent as `Authorization: Bearer <key>`. A render key
renders; a publish key also publishes over HTTP (part 5). A key
is printed once, when made, and only its SHA-256 is stored. Revoking takes
effect on the next request. The log names the key's id, never the key.

The commands run on the server's own machine need no key: whoever can write the
data folder is in charge of it.

Limits: keys do not expire, are not tied to particular templates, and wrong
keys are not slowed down. The server speaks plain HTTP, so TLS has to be in
front of it before it is reached from another computer.

### Checked

Automated tests of making, listing and revoking keys, the stored hash not
holding the key, and a running server refusing no key, a wrong one and a revoked
one. Not yet run on Linux or Windows.

## Part 4: SQL reports

A template with a `report.toml` gets its data from the server's database:

```text
gst-invoice/
  report.typ
  report.toml
  queries/invoice.sql
  queries/items.sql
```

```toml
connection = "billing"

[params]
invoice_no = { type = "text", required = true }   # text, number, boolean, date

[queries]
invoice = { file = "queries/invoice.sql", rows = "one" }
items = { file = "queries/items.sql", rows = "many" }
```

```sql
select name, hsn, qty, rate, gst
from invoice_items
where invoice_no = :invoice_no
order by line_no
```

The request is `{"template": "gst-invoice", "params": {"invoice_no": "A-1"}}`,
and from the command line `render <folder> --params params.json -o out.pdf`.
The data has each parameter under its name and each query's result under the
query's: an object for `one`, a list for `many`. Queries run in the order
written, and a later one can use `:invoice.customer_id` from an earlier query of
one row. A request that sends `data` runs no query.

The connection is in the server's `config.toml`, never in the template:

```toml
max_rows = 10000              # for one query

[connections.billing]
url = "postgres://report_reader@localhost:5432/billing"
password_env = "BILLING_PASSWORD"   # or password_file = "…"
```

- Values are bound, never pasted into the SQL.
- Each file holds one `SELECT`. All run in one read-only, repeatable-read
  transaction, limited by `timeout_seconds`.
- A `one` query must find exactly one row, so that a wrong number does not
  print a blank report.
- The database writes the JSON, so numbers arrive with their digits. Typst then
  reads them as 64-bit numbers, exact to about 15 digits, as it does for sent
  data.
- Give the server a database user that can only read what reports need. A
  read-only transaction does not stop every effect a function can have.

Limits: PostgreSQL only; **connections are not encrypted**, so the database
should be on the same machine or a private network; a new connection is made
for each request.

### Checked

Automated tests against PostgreSQL 16: binding, a value written to change the
query, the column of an earlier query, exact numbers, the row and time limits,
writes refused, and the GST invoice rendering the same from queries as from the
same data sent. They need `TYPESMITH_TEST_POSTGRES` and otherwise pass without
running; CI sets it on Linux only.

## Part 5: publish from Studio

**File → Publish…**, or Publish on the ribbon, asks for the server's address, a
username and password or a publish key, the template's name and a version, and
whether it is a draft. The server name and username are remembered; the password
or key is kept only until Studio closes. A version that is not a draft then
[waits to be approved](approvals-and-users.md). The
document has to be saved, so that the files beside it can be found.

Studio lays the document out and sends what that read:

- the document, as `report.typ`
- included files, images and other files it reads, without the sample data
- the data's schema, `report.toml` and its query files
- used packages, and the `fonts/` folder
- the files of this computer's fonts that appear on a page. The dialog names
  them: check that their licences allow copying them to a server.

After publishing it shows what was sent, an example request and any warnings.
For a report with queries it takes parameters, asks the server for the data and
can use that as the document's sample data. That is real data, written to a file
beside the document.

The server takes over HTTP what the command line takes from a folder. All three
need a publish key:

| Request | What it does |
| --- | --- |
| `POST /api/v1/templates/{name}/versions/{version}` | Publishes a ZIP of a template folder; `?draft=true` for a draft |
| `GET …/example` | An example render request |
| `POST …/data` | Runs the version's queries with `{"params": {…}}` and returns the data |

A ZIP may hold 2000 files and `max_template_bytes` (50 MB), and nothing that
would be written outside its folder.

Limits:

- Only what laying out the document with its sample data reads is found. A file
  that only other data reaches, and a font named inside an SVG, are left out.
- The server's connections and passwords are set on the server, not in Studio.
- The address should be `https` unless the server is on this computer. The
  server itself speaks plain HTTP.

### Checked

Automated tests of what is gathered, unsafe ZIP files, and a template gathered
by the engine being published over HTTP, refused to a render key and rendered,
and query data being returned to a publish key. A version and a draft were
published from the dialog on macOS, and the version rendered. Getting query data
and using it as sample data have not been tried in the app, and nothing here has
run on Linux or Windows.

## Part 6: background jobs

A job is a render that is asked for now and collected later. Its request is the
same as for `/api/v1/render`, and either scope of key can send one.

| Request | What it does |
| --- | --- |
| `POST /api/v1/jobs` | Accepts a job: `202` with `{"id": …, "status": "queued"}` |
| `GET /api/v1/jobs` | The newest 200 jobs; `?status=failed` for one status |
| `GET /api/v1/jobs/{id}` | How it stands, with why it failed |
| `GET /api/v1/jobs/{id}/pdf` | The PDF, once the status is `done` |
| `POST /api/v1/jobs/{id}/cancel` | Cancels one that has not finished |
| `POST /api/v1/jobs/{id}/retry` | Queues a failed or cancelled one again |

A render key sees only the jobs it sent; a publish key sees all. On the server's
machine there are `job list`, `job retry` and `job cancel`.

The status is `queued`, `running`, `done`, `failed` or `cancelled`.

- The job is written to SQLite before it is accepted. What was running when the
  server stopped is queued again at the next start.
- The version is fixed when the job is accepted. A report's queries run when the
  job does, so the PDF shows the data of that moment.
- A lost or full database and a crashed worker are tried again, three times in
  all, after 30 seconds and then 2 minutes. Anything else, a timeout included,
  fails at once.
- A finished job, with its request and PDF, is removed after 24 hours.

```toml
job_workers = 2               # at once; default half of workers
job_attempts = 3              # 1 for no automatic retries
job_retry_seconds = 30        # before the second; each later wait is 4 times it
job_hours = 24                # how long a finished job is kept
max_queued_jobs = 10000       # more are refused with `busy`
```

Limits:

- A job stopped part way is done again, so it may be rendered twice.
- Cancelling a job that is being rendered throws the result away, but does not
  stop the worker.
- A request sent twice makes two jobs.
- One server for a data folder.
- A client has to ask for the status. Webhooks and email come in Phase 10.

### Checked

Automated tests: a job's PDF being the same as a direct render, keys seeing only
their own jobs, a broken template failing once, an unreachable database being
tried three times, the state changes, and a server killed with jobs waiting
finishing all of them after a restart. Not tried: a power cut, a large queue,
and speed. Not yet run on Linux or Windows.

## Part 7: storage and deployment

### Where things are

Everything is in the data folder: `typesmith.db`, published templates under
`files/`, and the PDFs of finished jobs under `jobs/`. The PDFs can go to an
S3-compatible bucket instead; templates, keys and the queue stay on disk.

```toml
[s3]
bucket = "reports"
region = "us-east-1"                      # default
endpoint = "https://s3.example.com"       # for a service other than Amazon's
prefix = "jobs"                           # default
```

The keys come from `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`, or the
machine's own role. The server writes and removes a small object when it
starts, so wrong settings stop it there.

A finished job, its PDF included, is removed after `job_hours` (24). Published
versions are kept for good.

### Backup and restore

```sh
typesmith-server backup typesmith-2026-12-25.zip [--with-key]
typesmith-server restore typesmith-2026-12-25.zip
```

A backup can be taken while the server runs. It holds the database, with its
templates, versions, keys (as hashes) and unfinished jobs, and the published
templates, and limits changed over the admin API. It leaves out finished jobs
that made a PDF, and `config.toml`, so
copy the settings and passwords yourself. It also leaves out `secret.key`, which
opens the stored passwords: keep a copy of that file apart from the backups, or
add `--with-key` and guard the backup. Without it a restored server cannot read
the passwords it kept, so enter them again. Restoring needs a data folder with no
database in it. Jobs that were waiting when the backup was taken run again.

### Running as a service

The server installs itself to run in the background:

```sh
sudo typesmith-server service install --admin asha    # the whole computer
typesmith-server service install --user --admin asha  # while you are signed in
typesmith-server service status|start|stop|restart|uninstall [--user]
```

On Windows run these from a terminal opened as administrator, or add `--user`.
Install asks for the admin's password; `--listen` sets the address (default
`127.0.0.1:8080`). The service runs its own copy of the program, so the one it
was installed from can be moved or removed. Run install again from a newer
program to update it. Uninstall keeps the settings and data. Settings that are
already there are never written over.

| | Whole computer | Signed-in user |
| --- | --- | --- |
| Linux | `systemd`, as the account `typesmith`; `/etc/typesmith`, `/var/lib/typesmith` | a user unit; `~/.local/share/typesmith-server` |
| macOS | `launchd` daemon, as `_typesmith`; `/Library/Application Support/TypeSmith Server` | a launch agent; the same folder under `~/Library` |
| Windows | a service, as `LocalService`; `%ProgramData%\TypeSmith Server` | a task at sign-in; `%LOCALAPPDATA%\TypeSmith Server` |

On Linux, `journalctl -u typesmith-server` shows what it prints (add `--user`
for a user's). On macOS it is in `Library/Logs/TypeSmith Server`, on Windows in
`log` in the service's folder; those two files are not trimmed. A Linux user's
service stops at sign-out unless `loginctl enable-linger` is on. On Windows,
stopping does not wait for renders in hand; jobs are queued again at the next
start.

`deploy/typesmith-server.service` is the unit for the whole computer, with the
steps to install it by hand at its head. Run the other commands as the service's
account:

```sh
sudo -u typesmith typesmith-server key create --publish --config /etc/typesmith/config.toml
```

With Docker:

```sh
docker build -t typesmith-server .
docker run -d --name typesmith -p 127.0.0.1:8080:8080 -v typesmith-data:/data typesmith-server
docker exec typesmith typesmith-server key create --publish
```

Other settings go in a `config.toml` mounted over
`/etc/typesmith/config.toml`, which has to keep `data_dir = "/data"` and
`listen = "0.0.0.0:8080"`.

### Logs and metrics

Logs are lines on standard output; `journalctl` or `docker logs` adds the time.
`GET /metrics` with a publish key gives, in Prometheus's text form, renders by
status, job attempts by outcome, render times, jobs by status, and how many
workers are busy. Counts start again when the server does.

### Checked

Automated tests: a backup from a running server restored and serving with the
same keys, metrics, and job PDFs kept in a stand-in for S3 written for the test.
**S3 has not been tried against a real server**, and the stand-in does not check
signatures. The Docker image was built and run on arm64: publishing, a render, a
job, a backup and a clean stop. The `systemd` unit has not been run.

## Admin API

For managing the server from elsewhere, and what the admin page uses. It takes
an admin key, which is made only on the server's machine:

```sh
typesmith-server key create --admin --name ops
```

An admin key can also do what publish and render keys do. Give it out as you
would the password of the machine, and reach the server over HTTPS.

All paths start with `/api/v1/admin`:

| Request | What it does |
| --- | --- |
| `GET /status` | Version, uptime, workers, jobs by status, whether a restart is needed |
| `GET /templates`, `GET /templates/{name}` | Templates, and the versions of one |
| `POST /templates/{name}/activate` | `{"version": "1"}` |
| `POST /templates/{name}/rollback` | `{}` for the one before, or `{"version": "1"}` |
| `POST /templates/{name}/tags` | `{"version": "1", "tag": "approved"}` |
| `GET /keys`, `DELETE /keys/{id}` | Lists and revokes keys; a key cannot revoke itself |
| `POST /keys` | `{"permissions": ["read"], "name": "billing"}`; any of `read`, `write`, `approve`. The key is shown once |
| `GET /settings`, `PATCH /settings` | The limits, and changes to them |
| `POST /restart` | Starts again with the settings as they are now |

Publishing, jobs and metrics are the requests of parts 5 to 7; an admin key sees
every job.

### Settings

`PATCH` takes `{"workers": 8, "job_hours": null}`, where `null` goes back to what
the file says. Only limits can be changed: `workers`, `timeout_seconds`,
`max_request_bytes`, `max_pdf_bytes`, `max_template_bytes`, `max_rows` and the
job settings. Each has a least and a most. The listen address, the data folder,
database connections and S3 stay in `config.toml`.

Changes are written to `settings.toml` in the data folder, never to
`config.toml`, which the service cannot write to. They take the place of what
`config.toml` says; an option the server was started with takes the place of
both, and cannot be changed here. To undo everything by hand, delete
`settings.toml`.

### Restart

The server finishes what it is doing, reads the settings again and serves, in
the same process, so it needs nothing outside to start it. Requests are refused
for the moment in between, and the metrics counts start again. There is no way
to stop it from here.

### Checked

Automated tests: each request refused to other keys, the template and key
actions, settings refused and accepted, and a restart after which the new limits
are in force. Not run in Docker or under `systemd`, or on Windows.

## Admin page

The server has a page at `/admin`, in the program itself, for use in a browser.
It signs in with a username and password, or a key, and has:

- **Overview:** version, running time, busy workers and jobs by status
- **Templates:** versions of each, make active, roll back, tag
- **Keys:** create keys with read, write and approve permissions, revoke
- **Jobs:** filter, fetch a PDF, cancel, retry
- **Settings:** change the limits, restart

The key is kept until the tab is closed or **Sign out**. Questions before a
change are asked inside the page. `admin_page = false` in
`config.toml` turns the page off; the API stays.

The server speaks plain HTTP, so from another computer put HTTPS in front of it
or the key can be read on the way. From this computer it is
`http://127.0.0.1:8080/admin`.

The page's looks follow Tailwind Plus components, used under its licence. The
classes are in `index.html` and `admin.js`; after changing them, build the
committed stylesheet again, which needs Node. Building the server does not.

```sh
pnpm --filter server-styles build
```

The page is three plain files under `crates/server/ui`, built into the program. It
loads nothing from anywhere else, and the server tells the browser to run only
those files and to let no other page frame it.

### Checked

An automated test that the page is served, and not when turned off. By hand in a
browser on macOS: signing in and out, making a version active, rolling back,
tagging, creating and revoking a key, retrying and cancelling a job, fetching a
PDF, saving a setting and restarting. In Chrome: signing in, making a version
active, retrying and cancelling a job and downloading a PDF. In Safari on a
simulated iPhone: signing in, the overview, jobs and opening a PDF; wide tables
scroll sideways. Not tried: Firefox, Edge, Android and a real phone.

Those checks were made before the change to the Tailwind Plus look. Since then:
the sign-in, overview, jobs, template, keys, settings and a question were looked
at in the built-in browser, wide and at phone size, and the sign-in and overview
in the built app.

## Server Manager app

**TypeSmith Server Manager** is a desktop app for looking after one or more
servers, in `manager/`. Its screens are the admin page's files, built into the
app; it loads nothing from a server but data.

Give the server's address, and a username and password or a key. The addresses of the last 20 servers
are remembered. The key is held only while the app is open, and to change to
another server, sign out. It warns when an address away from this computer is
not `https`. A PDF is saved where you choose.

The app sends requests itself, only to paths under `/api/v1/`, and follows no
redirects.

The server comes inside the app. Above the sign-in form, **This computer**
installs it as a service, for the computer or the signed-in user, then starts,
stops, restarts, updates or removes it, using the commands under *Running as a
service*. For the whole computer the system asks for an administrator's
password. Closing the app leaves the server running.

```sh
cargo run -p typesmith-manager                          # to try it
TYPESMITH_SERVER=$PWD/target/debug/typesmith-server cargo run -p typesmith-manager   # with service controls
# installers: put a release build of the server at
# manager/src-tauri/binaries/typesmith-server-<target triple>, then
cd manager/src-tauri && ../../app/node_modules/.bin/tauri build --config tauri.bundle.conf.json
```

The release workflow builds it with the server inside.

### Checked

Automated tests of the addresses it will ask and of a refusal and a redirect. In
the built app on macOS, clicked through: opening a template, rolling back,
retrying and cancelling a job, saving a PDF through the save dialog, and signing
out. The test key was filled into the sign-in form by a temporary hook, not
typed. The app has not been run on Linux or Windows.

## Background service: checked

On macOS, for the signed-in user: install, status, stop, start, restart, a
killed server being started again, installing over it, and uninstall.

On Debian 12 with `systemd` 252, in a container, for the whole computer and for
a signed-in user: the same steps, and the server running again after a reboot.
The user's test had lingering on. Without `systemd`, install changes nothing.

**Not tried:** the whole-computer service on macOS, and anything on Windows,
including that it compiles.

## Checked on Linux, 26 December 2026

In a container on Ubuntu 24.04 (arm64): every step CI runs, with the database
tests against PostgreSQL 18. The release server, on eight processors and a
report of one page with a 40-row table:

| Measure | Result |
| --- | --- |
| Renders one at a time | about 700 a second, 2 ms at the 95th percentile |
| Renders eight at a time | about 2,370 a second, 6 ms at the 95th percentile |
| Jobs submitted, 32 at a time | 7,952 accepted in 5 seconds |

The server and its render processes were killed once while jobs were being
submitted and three times while they ran. All 7,952 accepted jobs finished, and
every PDF was complete. A power cut was not tried: killing the processes does
not show what a disk keeps when the power goes.
