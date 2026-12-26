# Phase 9: data sources and reuse

Status: started 26 December 2026.

## Parts

| Part | Contents |
| --- | --- |
| 1 | Connection manager in Studio: JSON, CSV, REST and PostgreSQL |
| 2 | Reports that name a connection, with parameters and queries, in Studio and Server; server connections of these types, managed from the admin page; a report as one file |
| 3 | MySQL, SQL Server and SQLite |
| 4 | MongoDB |
| 5 | Oracle, downloading Oracle Instant Client when first chosen |
| 6 | Shared blocks, subreports and charts |

## Decisions

- No Java. Database drivers are Rust libraries built into the programs. Oracle
  is the exception: it needs Oracle's own Instant Client, which is downloaded
  when an Oracle connection is chosen, after showing Oracle's licence. Databases
  outside this list, such as DB2 or Snowflake, are not covered; JDBC can be
  reconsidered if one is needed.
- Studio and Server each keep their own connections. A report names one, such as
  `billing`, and each side resolves the name. A server takes only the name from
  a report: its own settings are used for everything else, and it refuses to
  publish a report that names a connection it does not have.
- A report can be one file. It may carry its connection, and, only if asked for
  when exporting, the password or token, written as it is.
- Studio keeps passwords and tokens in the system keychain: macOS Keychain,
  Windows Credential Manager or the Linux Secret Service. The list of
  connections, without secrets, is `connections.json` in the app's data folder.

## Part 1: connection manager

**File → Connections…**, the Connections button on the ribbon, or **Manage
connections…** in the Data panel. A connection is only the source: its name,
type, address and sign-in. It is saved and tested here; what a document reads
from it is set in the Data panel (part 2).

| Type | What it reads |
| --- | --- |
| JSON | A file, or JSON typed into the connection |
| CSV | A delimited file. Plain numbers can be read as numbers; a value with a leading zero stays text |
| REST | `GET` or `POST`, with headers and a password, token or key; a dotted path picks the rows |
| PostgreSQL | One `SELECT` for each entry, in a read-only transaction, over an encrypted connection unless that is turned off |

A saved password or token is only sent to the address and user it was saved
with. A web address that signs in does not follow redirects. Headers typed in
the Headers box are saved in `connections.json`, so secrets belong in **Sign
in**, not there.

Limits: a file or web answer may be 10 MB; a number read from CSV loses trailing
zeros (`10.50` is `10.5`); a column can hold both numbers and text, such as codes
with and without a leading zero (turn number reading off for those); there is no
paging of web answers.

## Part 2: reports that read a connection

### In Studio

The top of the Data panel chooses the document's connection. Below it are the
query parameters and the data entries: each has a name, one row or many, and

- for PostgreSQL, a `SELECT`, with `:invoice_no` for a parameter and
  `:invoice.customer` for a column of an earlier one-row entry;
- for JSON, CSV and REST, where the rows are (`data.items`); for REST also what
  to add to the address (`invoices/{invoice_no}`).

**Preview** shows the JSON. **Refresh data** also puts it into the document's
data file, so fields such as `invoice.customer` can be inserted and a table row
repeated over `items`. The settings are saved as `report.toml`, with SQL in
`queries/`, beside the document. They belong to the folder, so give each report
that reads data a folder of its own.

### On a server

**Connections** in the admin page (and the Server Manager) adds, tests, changes
and deletes them; this needs an admin. They take effect at once. Those in
`config.toml` still work, and are changed there; they are not encrypted.

Added connections are kept, **with their passwords as they are**, in
`connections.json` in the data folder, which only the server's user can read on
macOS and Linux. **A backup contains it.** A JSON or CSV file, or a certificate,
is read only from the `connection-files` folder of the data folder, and is put
there by whoever runs the server.

The data comes from the server's connection at each request:

```json
POST /api/v1/render
{ "template": "gst-invoice", "params": { "invoice_no": "A-1" } }
```

### One file

**File → Export Report File…** writes `name.tsreport`, a ZIP of the document,
the files, fonts and packages it uses, `report.toml`, the queries,
`connections.toml` (the one connection it names) and, unless unticked, the
sample data. **Include the password or token** is unticked to begin with.

- **Studio** opens it like a document, and writes it again each time the
  document, its data or its data settings are saved. A connection of the same
  name on this computer is used; otherwise the panel offers to add the one in
  the file.
- **A server** takes it from the admin page (**Templates → Upload a report
  file**), from the publishing API, or on the command line:

```bash
typesmith-server render gst-invoice.tsreport --params params.json -o out.pdf
```

It removes `connections.toml` and the sample data when a report is published.

Publishing from Studio and publishing a folder work as before.

## Checked

Automated tests of each reader, the sign-in headers, refused redirects, the
shared report runner (parameters bound, read-only, row and time limits), server
connections, the report file and the data file, and, against PostgreSQL 18, reads
and refused writes.

By hand on macOS, with a test PostgreSQL:

- Server: upload refused without the connection; connection added and tested over
  the API; published, approved and rendered by the API and the command line.
- Admin page: the connection list and edit form; a report file uploaded.
- Studio: a report file opened, its connection added, data refreshed and written
  back into the file, and exported without a password.

Not yet tried by hand: a password or token anywhere, REST, CSV and JSON
connections from the Data panel, Preview, typing a new query, adding a connection
in the admin page's form, the Server Manager's upload, and opening a report file
from the Open dialog. Nothing here has run on Linux or Windows.
