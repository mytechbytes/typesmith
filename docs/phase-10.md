# Phase 10: scheduling and batch

Status: started 26 December 2026. Parts 1 and 2 are built.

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
rendered. Studio keeps `[batch]` when it saves a report, but has no screen for
it: write it by hand, and publish.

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
- **A schedule keeps running after its maker's key is revoked or account
  disabled.** Pause or delete it.
- Results are removed after `job_hours`. Until part 3 sends them by email, they
  have to be fetched before then.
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
