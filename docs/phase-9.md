# Phase 9: data sources and reuse

Status: started 26 December 2026.

## Parts

| Part | Contents |
| --- | --- |
| 1 | Connection manager in Studio: JSON, CSV, REST and PostgreSQL |
| 2 | Reports that name a connection, with parameters and queries, in Studio and Server; server connections of these types, managed from the admin page; a report as one file |
| 3 | MySQL, SQL Server and SQLite |
| 4 | MongoDB |
| 5 | Oracle |
| 6 | Shared blocks, subreports and charts |

## Decisions

- No Java. Database drivers are Rust libraries built into the programs. For
  Oracle this is Oracle's own driver, `oracledb`, **which is still a beta**; no
  Instant Client is needed. Databases outside this list, such as DB2 or
  Snowflake, are not covered; JDBC can be reconsidered if one is needed.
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

Parts 3 and 4 add more databases to the same list.

## Part 2: reports that read a connection

### In Studio

The top of the Data panel chooses the document's connection. Below it are the
query parameters and the data entries: each has a name, one row or many, and

- for a SQL database, a `SELECT`, with `:invoice_no` for a parameter and
  `:invoice.customer` for a column of an earlier one-row entry; for MongoDB, a
  pipeline (part 4);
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

## Part 3: MySQL, SQL Server and SQLite

Studio, the admin page and reports treat them as they do PostgreSQL. Each entry
is one query that starts with `select` or `with`, and `:name` values are bound,
never written into the text.

| Type | How nothing is written | Notes |
| --- | --- | --- |
| MySQL, MariaDB | A read-only transaction | Port 3306. All the entries see the data at one moment |
| SQL Server | **A transaction that is always rolled back** | Port 1433, SQL Server sign-in only. Read the warning below |
| SQLite | The file is opened read-only | A file path; a server reads it only from `connection-files` |

**SQL Server has no read-only transaction. Give its connection a login that can
only read**, for example one in the `db_datareader` role and no other. Rolling
back undoes an ordinary write, but a query written to commit could still change
data if the login is allowed to. The connection form says this too.

Exact numbers keep their digits from MySQL and SQL Server. SQLite stores
decimals as binary numbers, so format them in the document. Dates come out as
`2026-12-26` or `2026-12-26T10:30:00`, and binary columns as hexadecimal.

With SQL Server, a value that is a number with a fraction is sent as text, which
the server converts to the column's type. A certificate file given for SQL
Server replaces the system's certificates rather than adding to them, and must
be `.pem`, `.crt` or `.der`.

## Part 4: MongoDB

Each entry is an aggregation pipeline and the collection it reads, written as
JSON where the SQL would be:

```
{
  "collection": "invoices",
  "pipeline": [
    { "$match": { "no": :invoice_no } },
    { "$lookup": { "from": "customers", "localField": "customer_id",
                   "foreignField": "_id", "as": "customer" } }
  ]
}
```

A `:name` stands where a JSON value goes, without quotes, and is passed as a
value: what a parameter holds is never read as part of the pipeline. Parameters
are numbers, true or false, or text, so turn text into a date or an id in the
pipeline: `{ "$dateFromString": { "dateString": :day } }` or
`{ "$toObjectId": :id }`, inside `$expr`.

`$out` and `$merge` are refused wherever they are. **Give a user with the `read`
role all the same.** Each entry is read on its own, so entries do not share one
moment as they do with the SQL databases.

A result keeps the fields the pipeline gives, including `_id` unless a
`$project` removes it. Ids and dates come out as text, decimals with their
digits. The connection can name a single server or, with **mongodb+srv**, a
cluster such as Atlas. The user is looked up in `admin` unless another database
is given.

## Part 5: Oracle

Oracle Database 12 or later, on 64-bit computers. A connection takes the host,
port (1521), **service name**, user and password. Each entry is one `select` or
`with`, in a read-only transaction, with `:name` values bound. Column names
written without quotes come out in small letters: `INVOICE_NO` is `invoice_no`.

- Numbers keep their digits. Dates and times come out as text; a time with a
  zone is turned into universal time and ends in `Z`.
- `XMLTYPE`, objects and similar types cannot be read; convert them with
  `to_char` or similar in the query.
- Encryption (TCPS) is **off** until ticked, as most listeners take plain
  connections. When on, the server's certificate must come from a public
  authority, or be in a wallet file named `ewallet.pem` given as the extra
  certificate file. The system's certificate store is not used.
- **Give a user that can only read.** A read-only transaction does not stop
  what a function called from a query does in a transaction of its own.

## Part 6: shared blocks, subreports and charts

All three are under **Insert → Report** in Studio, and all are plain Typst that
can be edited in the source.

### Charts and subreports

Both read lists of the document's data, such as the results of its queries, so
add the data first. Inserting one writes `typesmith/lib.typ` beside the document
and imports it as `ts`.

```typ
#ts.bar-chart(json(dc-file).at("sales", default: ()), label: "region", value: "total", title: "Sales")
#ts.line-chart(rows, label: "month", value: "total")
#ts.pie-chart(rows, label: "region", value: "total")
```

A subreport repeats a block for each row of one list, with the rows of another
that name it. Each comes from one query, however many parents there are:

```typ
#ts.subreport(customers, invoices, key: "id", match: "customer_id", (customer, lines) => [
  == #customer.name
  ...
])
```

The dialog writes a heading and a table of the lines' columns to start from.
Charts show one series; many labels, or long ones, get crowded.

### Shared blocks

**Shared block** keeps a library of pieces of Typst, such as a letterhead or
terms, in Studio's data folder. Inserting one copies it to `blocks/name.typ`
beside the document and includes it there.

The copy is brought up to date from the library when the block is saved, and
when the document is opened, exported or published. A published version carries
its own copy and never changes: publish again to update it. Deleting a block
from the library leaves the copies. Change a block in the library, not in the
copy, which is written over.

A block does not see the report's data. The library is per computer, and is not
shared between computers.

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

Parts 5 and 6: Oracle against Oracle Database Free in a container (column
types, refused writes, 5000 rows, a wrong password), without encryption. Charts,
a subreport and a shared block were published to a server and rendered; the
dialogs have component tests.

Not yet tried by hand: Oracle over TCPS; Oracle, charts, subreports and shared
blocks in Studio's and the admin page's windows; a password or token anywhere, REST, CSV and JSON
connections from the Data panel, Preview, typing a new query, adding a connection
in the admin page's form, the Server Manager's upload, and opening a report file
from the Open dialog. Nothing here has run on Linux or Windows.
