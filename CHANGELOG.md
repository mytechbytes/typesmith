# Changelog

## Unreleased

- The server installs itself to run in the background, for the whole computer or
  the signed-in user: `typesmith-server service install`.
- Server Manager carries the server, and installs, starts, stops and removes it.

## 1.0.0 (2026-12-26)

Adds TypeSmith Server and TypeSmith Server Manager, and data connections.

### Studio

- Connections to JSON, CSV, REST, PostgreSQL, MySQL and MariaDB, SQL Server,
  SQLite, MongoDB and Oracle, with passwords kept in the system keychain
- Reports with parameters and queries, and a report as one `.tsreport` file
- Charts, subreports and shared blocks
- Publish to a server, with a key or a username and password
- Preview a template and choose a package's version
- New window layout, with one tool window on each side

### Server (new)

- Renders published templates over HTTP or from the command line
- Versions, rollback and approval before a published report goes live
- Keys, users and roles; an admin page in the browser and an admin API
- Background jobs, batches to a ZIP or one PDF, and schedules in a time zone
- Email and signed webhooks, PDF passwords and PDF signing
- Backup and restore, S3 storage for job files, metrics, `systemd` and Docker

### Server Manager (new)

- A desktop app for looking after one or more servers

### Known limits

- Windows builds have not been tried in use. Builds are not signed.
- The server speaks plain HTTP; put HTTPS in front of it.
- The Oracle driver is a beta.
- Email has not been tried with a real mail server, nor signing with a
  certificate from a certificate authority.
- PDF/A output has not been checked with a validator.
- No export to HTML, DOCX or XLSX.

## 0.1.0 (2026-12-25)

First release of TypeSmith Studio.

- Design view that edits on the page, and Source view, over the same `.typ` file
- Text, paragraph and style formatting, lists, find and replace
- Pictures, shapes, layout blocks, headers, footers and page setup
- Tables with merging, borders, repeating headers and spreadsheet copy and paste
- Data from JSON, formulas, repeating rows, totals, grouping, QR codes and barcodes
- Typst packages and templates
- Contents, footnotes, references and citations
- Comments, tracked changes, spelling, grammar and accessibility checks
- Reading view, print preview, rulers, guides, read aloud
- Search for any button or menu item
- Export to PDF, PDF/A, PNG, JPEG, SVG and ZIP; print

### Known limits

- Windows and Linux builds have not been tried.
- PDF/A output has not been checked with a validator.
- No export to HTML, DOCX or XLSX.
