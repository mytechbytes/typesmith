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

Data sources other than SQL databases, scheduling, email, batch, users and the
web portal come in later phases.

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

Still open: which database part 4 supports first.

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
typesmith-server serve --templates ./templates
typesmith-server render ./templates/gst-invoice --data data.json -o invoice.pdf
```

`POST /api/v1/render` takes `{"template": "gst-invoice", "data": { … }}` and
returns the PDF. A refusal is `{"error": …, "message": …, "problems": […]}`:

| Status | `error` | Cause |
| --- | --- | --- |
| 400 | `bad_request`, `bad_data` | The request or the data is wrong |
| 404 | `unknown_template` | No template of that name |
| 413 | `too_large` | The request or the PDF is over its limit |
| 422 | `template_error` | The template cannot be laid out |
| 500 | `internal` | A worker failed |
| 503 | `busy` | No worker became free in time |
| 504 | `timeout` | The render took too long |

Defaults, each with an option of `serve`: listen on `127.0.0.1:8080`, one worker
for each processor, 30 seconds, 5 MB of request and 50 MB of PDF.

Limits of this part:

- There are no API keys until part 3, so the server listens only to its own
  computer unless told otherwise.
- A worker's memory is not limited.
- A package has to be copied into the template by hand until publishing does it.
- Publishing, versions and SQL reports are not there yet.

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
