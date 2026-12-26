# Phase 9: data sources and reuse

Status: started 26 December 2026.

## Parts

| Part | Contents |
| --- | --- |
| 1 | Connection manager in Studio: JSON, CSV, REST and PostgreSQL; test, preview, use as a document's data |
| 2 | Reports that name a connection, with parameters, in Studio and Server; server connections of these types, managed from the admin page |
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
  `billing`, and each side resolves the name. A report never carries an address
  or a password.
- Studio keeps passwords and tokens in the system keychain: macOS Keychain,
  Windows Credential Manager or the Linux Secret Service. The list of
  connections, without secrets, is `connections.json` in the app's data folder.

## Part 1: connection manager

**File → Connections…**, the Connections button on the ribbon, or **Data from a
connection…** in the Data panel. A connection is saved under a name, tested, and
its data previewed (the first 100 rows). **Use in document** puts up to 10,000
rows into the document's data file under a name you choose, keeping what is
already there. It is a copy: use it again to refresh.

| Type | What it reads |
| --- | --- |
| JSON | A file, or JSON typed into the connection |
| CSV | A delimited file. Plain numbers can be read as numbers; a value with a leading zero stays text |
| REST | `GET` or `POST`, with headers and a password, token or key; a dotted path picks the rows |
| PostgreSQL | One `SELECT` in a read-only transaction, over an encrypted connection unless that is turned off |

A saved password or token is only sent to the address and user it was saved
with. A web address that signs in does not follow redirects. Headers typed in
the Headers box are saved in `connections.json`, so secrets belong in **Sign
in**, not there.

Limits: a file or web answer may be 10 MB; a number read from CSV loses trailing
zeros (`10.50` is `10.5`); a column can hold both numbers and text, such as codes
with and without a leading zero (turn number reading off for those); there is no
paging of web answers.

### Checked

Automated tests of each reader, the sign-in headers, refused redirects, the list
and data files, and reads, limits and refused writes against PostgreSQL 18. In
the app on macOS: a PostgreSQL query over TLS with a certificate file, CSV and
REST previews, and CSV rows added to a document's data. The keychain was checked
by a test that is run by hand.

Not yet tried in the app: saving a connection with a password, the type and
sign-in pickers, choosing files, deleting, and JSON connections. Nothing here has
run on Linux or Windows.
