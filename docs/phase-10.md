# Phase 10: scheduling and batch

Status: started 26 December 2026. Part 1 is built.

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
