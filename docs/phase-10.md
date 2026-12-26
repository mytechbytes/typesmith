# Phase 10: scheduling and batch

Status: started 26 December 2026. All five parts are built.

## Parts

| Part | Contents |
| --- | --- |
| 1 | Batches: a ZIP or one merged PDF, with per-record errors |
| 2 | Schedules in a time zone |
| 3 | Email and webhooks |
| 4 | PDF passwords |
| 5 | PDF signing |

## Decisions

- A batch is given its records, or the report's own query lists them.
- A schedule that was missed while the server was off runs once for **every**
  time that was missed, up to a limit.
- Finished files are sent by email, through an SMTP server set in
  `config.toml`, and announced to webhooks.
- Typst cannot protect or sign a PDF, so parts 4 and 5 are a step after
  rendering. Signing comes last, and is tried with a self-made certificate.

## Part 1: batches

A batch renders one published template many times.

| Request | What it does |
| --- | --- |
| `POST /api/v1/batches` | Accepts a batch: `202` with its `id` and `total` |
| `GET /api/v1/batches` | The newest 100 |
| `GET /api/v1/batches/{id}` | Counts, and the first 1000 records that failed, each with why |
| `GET /api/v1/batches/{id}/output` | The ZIP or PDF, once the status is `done` |
| `POST /api/v1/batches/{id}/cancel` | Stops one that is running |
| `POST /api/v1/batches/{id}/retry` | Renders again what failed or was cancelled, then makes the output anew |

On the server's machine there are `batch list`, `batch retry` and `batch cancel`,
and the admin page lists them under **Jobs**. Keys see batches as they see jobs.

```json
{ "template": "invoice", "output": "zip",
  "records": [
    { "name": "INV-1", "params": { "invoice_no": "INV-1" } },
    { "name": "INV-2", "data": { "invoice": { "no": "INV-2" } } }
  ] }
```

`output` is `zip` (the default) or `merged`. A record has `params`, for a report
with queries, or `data`. `params` beside `records` are given to every record that
has no `data`.

### Records from a query

Without `records`, the report lists them itself. Add to its `report.toml`:

```toml
[batch]
file = "queries/batch.sql"   # for a file or web connection: records, path
name = "invoice_no"          # the column that names each PDF; optional
```

```sql
select invoice_no from invoices where month = :month
```

```json
{ "template": "invoice", "params": { "month": "2026-05" } }
```

Each row is one record. Its columns that are parameters of the report become that
record's parameters. Only the parameters the batch query reads have to be sent.
The query runs when the batch is sent; each record's own queries run when it is
rendered. In Studio, set it up under the document's connection: tick **One PDF
for each row of a query** and name the columns. Then publish.

### How it runs

- Each record is a job: it is retried like one, and survives a restart. Jobs
  sent on their own go ahead of a batch's records.
- A batch is `running`, then `done` if any record was rendered, or `failed`.
  A ZIP with failures holds `errors.json`. A merged PDF leaves them out.
- Records keep the order they were given in.
- A batch is removed, with its files, `job_hours` after it finishes. A backup
  keeps only running ones, which render again after a restore.

```toml
max_batch_records = 10000   # in one batch; no more are taken while so many wait
```

A batch query also stops at `max_rows`, and the request at `max_template_bytes`.

### Limits

- **The output is put together in memory.** See the measurements below. One
  batch is assembled at a time.
- A merged PDF has no outlines or accessibility tags, and repeats each record's
  fonts, so it is not much smaller than the files apart.
- Sending a batch twice makes two.

### Checked

Automated tests over HTTP: a ZIP and a merged PDF, a record that fails, records
listed by a query on SQLite, and the state changes.

10,000 copies of the sample GST invoice, 10 of them with bad data, on an
8-processor Apple Silicon Mac, release build:

| Output | Time | Size | Server memory, about |
| --- | --- | --- | --- |
| ZIP, server killed at 4,054 and started again | 60 s | 236 MB | 0.7 GB |
| Merged PDF, 9,990 pages | 61 s | 210 MB | 1.7 GB |

Memory was sampled twice a second, so the true peak may be higher. Not tried: S3,
a query of 10,000 records, the Server Manager's saving of a ZIP, and Linux or
Windows.

## Part 2: schedules

A schedule sends a job or a batch at set times in a time zone. Admins, and
those who may both publish and read, make them, through the API or the **Schedules** page of the admin screens.

| Request | What it does |
| --- | --- |
| `POST /api/v1/schedules` | Adds one |
| `GET /api/v1/schedules` | All of them, with when each is next due |
| `GET /api/v1/schedules/{id}` | One, with what it sends and its latest 20 runs |
| `PUT /api/v1/schedules/{id}` | Replaces it |
| `DELETE /api/v1/schedules/{id}` | Removes it |
| `POST /api/v1/schedules/{id}/pause`, `resume`, `run` | Stops it, starts it again, or sends it once now |

On the server's machine there are `schedule list`, `schedule pause` and
`schedule delete`.

```json
{ "name": "Monday sales", "cron": "0 6 * * 1", "timezone": "Asia/Kolkata",
  "batch": { "template": "invoice", "output": "zip",
             "params": { "month": "$last_month" } } }
```

`job` or `batch` holds the request that `/api/v1/jobs` or `/api/v1/batches`
takes. A batch with no `records` runs the report's `[batch]` query each time.

### When it runs

`cron` has five fields: minute, hour, day of the month, month and day of the
week (0 or 7 is Sunday). Each is `*`, a number, a range, a list or a step. When
both days are given, either will do. Names such as `MON` are not read.

A time that the clocks skip runs that much later; one they pass twice runs once.

A parameter that is exactly `"$date"`, `"$yesterday"`, `"$month"` or
`"$last_month"` is filled in for the day the run was due, as the zone's clocks
show it, so a run made up later still reports on its own day. Queries read the
data when the run is made, not as it was when it was due.

### Missed runs

Times missed while the server was off are all run when it is back, the newest
`schedule_catch_up` of them for each schedule. Older ones are noted as skipped.
Pausing is different: resuming carries on from now, and `run` while paused still
sends once.

```toml
schedule_catch_up = 100   # missed times made up, for each schedule
```

### Things to know

- A run is `queued` once its job or batch is accepted. Whether that then
  rendered is shown under **Jobs**. It is `failed` if it could not be accepted.
- Jobs and batches made by a schedule belong to whoever made the schedule, so
  other keys without the right to see all jobs do not see them.
- **A schedule is paused when its maker's key is revoked or account disabled.**
  The list says why. Resuming it makes it the schedule of whoever resumed it.
- Results are removed after `job_hours`. Have them emailed (part 3), or fetch
  them before then.
- Stopping the server at the instant a run is being accepted can send it twice.
- The newest 200 runs of each schedule are kept.
- Backups hold the schedules. Restoring an old one makes up the times since it
  was taken, so pause what should not run again.

### Checked

Automated tests of the cron times, including clock changes, of the catch-up
limit and of the dates, and over HTTP who may schedule, run now, pause and
delete. By hand on a scratch server: what is refused, running a
job and a batch, a restart after 130 missed hours (100 run, 30 skipped), a dated
parameter on a SQLite report, and adding, changing and pausing on the admin page.
Not tried: a wait for a real due time beyond what a restart shows, and Linux or
Windows.

The admin page lists each schedule with its times in words and how its last
run ended: done, some failed, failed, or not delivered. **History** lists the
last 20 runs with why any failed, and that is still known after the job itself
has been removed. A run of a job removed before this was recorded shows "sent".

## Part 3: email and webhooks

A finished PDF or ZIP is emailed, and webhooks are told how a job or batch ended.

### Setting up

Nothing is sent until `config.toml` says how, and to where.

```toml
public_url = "https://reports.example.com"  # where download links lead

[email]
host = "smtp.example.com"
security = "starttls"          # or "tls"; "none" only for this machine
port = 587                     # optional
username = "reports"           # optional
password_env = "SMTP_PASSWORD" # or password_file
from = "Reports <reports@example.com>"
domains = ["example.com"]      # who may be mailed; "*" for anyone
attach_bytes = 10000000        # a larger file is sent as a link

[webhooks]
hosts = ["hooks.example.com"]  # "*" for any host, over https
secret_env = "WEBHOOK_SECRET"  # or secret_file; 16 characters or more
```

An `http` webhook is allowed only for a host that is listed by name. Redirects
are not followed. With `"*"`, anyone who may render can have the server call any
`https` address it can reach, including ones inside your network.

### Setting up in the admin page

Email, webhooks and signing can also be set up under Settings, by an admin. What
is set up there takes the place of the same section of `config.toml` after a
restart, and Remove goes back to the file. Passwords, the webhook secret and the
signing key are sealed with `secret.key` in `delivery.json` in the data folder,
and are never shown again. A kept mail password is asked for again if the server,
port, security or username changes. Use HTTPS when typing them from another
machine.

### Asking

Add `deliver` to a job or a batch, and so to a schedule:

```json
{ "template": "invoice", "params": { "month": "2026-05" },
  "deliver": { "email": ["accounts@example.com"], "subject": "May invoices",
               "webhooks": ["https://hooks.example.com/reports"], "each": true } }
```

`each` is for batches: every record's own PDF is mailed to its address. With
`records`, give each an `email` list. With `[batch]`, name the column:

```toml
[batch]
file = "queries/batch.sql"
name = "invoice_no"
email = "customer_email"   # one address, or several parted by commas
```

Without `each`, that column is not used, so trying a batch mails no customer.
An address that may not be mailed does not stop the batch; its delivery fails
and says why.

### What is sent

- **Email** is sent only when there is a file: nothing is mailed for a job or
  batch that failed. Each address gets its own message. The file is attached, or
  linked if larger than `attach_bytes`.
- **Webhooks** are told of success, failure and cancelling, with a `download`
  link on success.

```json
{ "event": "batch.done", "id": "...", "template": "invoice", "version": "3",
  "status": "done", "total": 120, "done": 118, "failed": 2,
  "download": "https://reports.example.com/api/v1/download/..." }
```

To check that a call is from this server, compute HMAC-SHA256 with the secret
over `X-TypeSmith-Timestamp`, a full stop and the body as received. It is
`X-TypeSmith-Signature`, after `sha256=`. Refuse old timestamps.

A **download link** needs no key: anyone who has it can read the file. It stops
working when the file is removed, `job_hours` after finishing.

### When sending fails

It is tried `job_attempts` times, waiting longer each time, unless the mail
server refuses it for good. `GET /api/v1/jobs/{id}` and
`/api/v1/batches/{id}` show how each went. Publishers and admins see the newest
100 at `GET /api/v1/deliveries` and under **Jobs** on the admin page, and can
send a failed one again (`POST /api/v1/deliveries/{id}/retry`, or
`delivery retry` on the server's machine).

### Things to know

- A server stopped while sending may send that message again.
- Mail goes one at a time, so thousands of records take a while.
- A delivery not sent within `job_hours` is dropped with its file.
- A schedule whose job or batch could not be accepted tells nobody.
- Rendering a batch again (`retry`) sends the new output again, and only those
  record mails that had not gone.

### Checked

An automated test with stand-in mail and webhook servers on the same machine:
refusals, an attachment, the signature, a link, a mail for each record from a
list and from a query, a failed job, and the allow-lists. **Not tried with a
real mail server**, so not over TLS or with a password, nor a real `https`
webhook.

## Part 4: PDF passwords

Add `protect` to a render, job, batch or schedule. PDFs are encrypted with
AES-256.

```json
{ "template": "payslip", "params": { "month": "2026-05" },
  "protect": { "password": "open-me", "print": false, "copy": false } }
```

| Field | Meaning |
| --- | --- |
| `password` | Needed to open the PDF |
| `owner_password` | Lifts the restrictions. A random one nobody knows if left out |
| `print`, `copy` | `false` asks readers not to allow it. Both default to `true` |

A password is one line of 1 to 127 bytes. Restrictions can be set without a
password, and **are only a request**: some readers and tools ignore them.

### A password for each record

With `records`, give each a `password`. With `[batch]`, name the column:

```toml
[batch]
file = "queries/batch.sql"
name = "employee_no"
password = "date_of_birth"
```

The column is always used. A record's own password comes before
`protect.password`. **A record with neither fails; it is never rendered without
one.** Each PDF in a ZIP has its own password; the ZIP itself has none. A merged
PDF has one, so it needs `protect.password`, and cannot be used together with
mailing each record its own PDF.

Guessable passwords, such as a date of birth, keep out only casual readers.

### How passwords are kept

Passwords waiting to be used are encrypted with `secret.key`, made in the data
folder on first start.

- A job's is erased once it has rendered. A failed one keeps it for retry, until
  the job is removed.
- A batch's is erased once every record has rendered.
- A schedule keeps its password. It is shown as `********`; send that back to
  keep it. A schedule cannot hold a password for each record: use a column.
- **Anyone with the whole data folder, or a backup, can read them**, as the key
  is there too. Guard backups. Without `secret.key` the kept passwords cannot be
  read.

The password does not travel with an email or webhook: tell readers another way.
A download link to a protected file gives the protected file.

### Checked

Automated tests over HTTP: a render, a job, a password for each record in a ZIP,
a merged PDF, and a schedule. A protected PDF was opened with its password, and
refused without it, by Poppler and macOS PDFKit. Not tried: Adobe Reader, or
phones.

## Part 5: PDF signing

The server signs PDFs with its own certificate, so that a reader can tell who
made a file and whether it was changed since.

```toml
[signing]
certificate = "signing.pem"  # PEM: the certificate, then any that vouch for it
key = "signing.key"          # PEM, not encrypted
reason = "Issued by Accounts"  # optional, shown by readers
```

The key is RSA, P-256 or P-384, and begins `BEGIN PRIVATE KEY`. To convert one:
`openssl pkcs8 -topk8 -nocrypt -in old.key -out signing.key`. **Anyone who can
read it can sign as you**: let only the server's account read it. It is not part
of a backup. The server does not start if the files cannot be read or do not
belong together.

Then add `"sign": true` to a render, job, batch or schedule. Without
`[signing]` such a request is refused, so nothing is given out unsigned by
mistake.

- The signature is not seen on the page; readers show it in their signature
  panel.
- Each PDF in a ZIP is signed; a merged PDF is signed once. A signed, merged
  batch cannot also mail each record its own PDF.
- With `protect`, the protected file is what is signed.
- An expired or not yet valid certificate signs nothing: the render or job
  fails.

### Trust

A reader trusts a signature only if it trusts the certificate. A self-made one
shows as unknown until each reader adds it. Publicly trusted document-signing
certificates usually keep the key in a hardware token or a cloud service, **which
this does not support**; it needs the key in a file, as a company's own
certificate authority gives.

There is no timestamp from an outside service, so after the certificate expires a
reader may no longer be able to say the signature was made while it was valid.

### Checked

An automated test with a certificate made for it: render, job, a ZIP and a merged
batch, with and without a password, each checked byte for byte. By hand,
Poppler's `pdfsig` and OpenSSL accepted signatures from RSA, P-256 and P-384
keys, and OpenSSL refused one with a changed byte. **Not tried: Adobe Reader, or
a certificate from a certificate authority.**

## Running a report from the admin page

**Run** takes a report's parameters as fields, or a template's data as JSON, and
makes one PDF or a batch, with the email, password and signing choices a schedule
has. It is shown to whoever may write; listing templates also needs read or
approve.

A batch can be listed by the report's `[batch]` query or by a CSV file, one row
a PDF. The columns `name`, `email` and `password` are each PDF's own. Every other
column is a parameter of the report, or else a field of the data. A data field is
read as a number or yes/no only where the template says it is one, in its schema
or parameters; otherwise it is text. Nested data fields cannot be given in CSV.
A `password` column must be filled in on every row.

## Checking before and after

- **Preview** on a schedule renders what it would make today, the first record
  for a batch, as a download. Nothing is sent, and the PDF is neither protected
  nor signed.
- **Settings** shows what email, webhooks and signing are set up, and lets an
  admin send a test email or webhook (an event named `test`), only to what
  `config.toml` allows.
- **Jobs** shows beside each job and batch whether what it sent was delivered,
  is still sending, or was not delivered.
- Batches can be searched by template name or id, narrowed by status, and paged.
  `GET /api/v1/batches` takes `search`, `status`, `limit` (100 at most) and
  `offset`, and answers `more` when there are older ones.

