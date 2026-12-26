# TypeSmith phase-wise plan

Status: draft for review, 23 December 2026. Section numbers such as §11 refer to the consolidated requirements.

## 1. The requirement in brief

A desktop designer (TypeSmith Studio) and a self-hosted report service (TypeSmith Server) that share one Typst rendering engine. A document is written like in Word, designed like a Jasper report, laid out with composable components, and remains an ordinary `.typ` file.

Three rules decide every design question:

1. Typst source is the document. Nothing printable exists only in the app.
2. Design, preview, PDF, print and server output come from the same layout.
3. Ordinary editing needs no Typst knowledge, and handwritten code is never damaged.

## 2. Starting point

**Decided on 23 December 2026:** TypeSmith is built from scratch around a source-first core. No code from the earlier `typesmithstudio` implementation is reused. Every feature in this plan, including rendering, data binding, tables and export, is new work.

The stack stays as in §18: Tauri, React and TypeScript for Studio, Rust for the engine and server, and the Typst compiler.

## 3. Core design

The first row is decided. The others are recommendations to confirm in Phase 0.

| Topic | Approach |
| --- | --- |
| Source of truth | The `.typ` text, parsed into a lossless syntax tree. A visual edit is a small patch to that text |
| Design surface | Draw the compiled Typst layout and map glyphs back to source positions for caret and selection. Do not imitate layout with HTML editing |
| `{{field}}` bindings (§7.2) | Show `{{…}}` in Studio. Store a Typst function call that reads data passed to the compiler, so data is never executed as code and other Typst tools can open the file |
| Comments and tracked changes | Typst comments or `metadata()`, never printed |
| Component definitions | One registry drives the palette, inspector, source generation and tests |

The design surface is the largest risk. Typing latency, caret movement across pages, input methods for Indic scripts and cross-element selection all depend on it, so it is proven before features are built on it.

## 4. Phases

Each phase ends with a demonstration in the real application. Size is relative effort (S, M, L, XL), not a date.

### MVP

| # | Phase | Main deliverables | Done when | Size |
| --- | --- | --- | --- | --- |
| 0 | Foundations and proof | Repository with `main` and `develop`, engine crates, in-process Typst compile to page images and PDF, Tauri shell, CI on three systems. Prototypes for source round-trip and the design surface | A handwritten `.typ` file opens, a paragraph is typed into on the page, unrelated source is byte-identical, a 10-page refresh is under 300 ms, Devanagari input works | L |
| 1 | Document core and workspace | Open, save, tabs, recovery-safe history, Source view, diagnostics, two-way sync, dockable panels, ribbon frame (§4, §5.1, §13) | Existing Typst files open, edit and save without loss. Errors show file, line and column | L |
| 2 | Writing experience | Typing, keyboard behaviour, selection, clipboard, character and paragraph formatting, lists, styles, find and replace (§5.2, §6) | A multi-page letter is written using only Design view | XL |
| 3 | Components and layout | Component registry, inline components, layout and shape components, images, inspector, resize, page and section setup, headers and footers (§5.3, §5.4, §7.1, §8.1–8.3, §8.5, §9, §10, §12) | Each component passes the §19.1 checklist | XL |
| 4 | Tables | Creation, merge, sizing, borders, header and footer repetition, Excel-style keys and clipboard (§11.1–11.6) | A table round-trips with desktop Excel and paginates correctly | L |
| 5 | Data and reporting | JSON, schema, parameters, expressions, repeating regions, bands, grouping, totals, conditional formatting, INR and date formats, QR and barcodes (§7.2, §8.4 except charts and subreports, §11.7, §15 MVP) | A GST invoice with Indian digit grouping reconciles against independently calculated totals | L |
| 6 | Packages and templates | Universe imports, caching, offline reuse, starters, parameter discovery, custom code, advanced Typst elements (§8.6, §14) | `invoice-pro` and `basic-report` work offline after the first download and can be edited | M |
| 7 | References, review and output | Contents, footnotes, citations, comments, tracked changes, proofing, reading views, export formats, print (§5.5–5.7, §5.9, §16 except password, signature and batch) | A reviewed report exports with no review data in the PDF | L |
| 8 | Server MVP | Console server for Linux: publish from Studio, immutable versions, API keys, sync render, SQL reports, durable jobs, SQLite WAL, local and S3 storage, optional Docker (§17.1–17.4) | Publish, roll back and render from a clean install. The server PDF matches Studio. No accepted job is lost on restart | L |

Phase 6 first deferred choosing a package's version from the app and previewing
a template (§14). Both were added later.

### Version 1 and later

| # | Phase | Main deliverables | Done when | Size |
| --- | --- | --- | --- | --- |
| 9 | Data sources and reuse | More databases, CSV, authenticated REST, shared blocks, subreports, charts | A parameterised database report renders in Studio and Server | M |
| 10 | Scheduling and batch | Time-zone schedules, email, webhooks, batch ZIP and merged PDF, PDF passwords and signing | A 10,000-record batch completes with per-record errors. A missed schedule recovers | M |
| 11 | Administration | Login, organisations, tenants, roles, quotas, audit log, portal | Cross-tenant access is refused. An MVP install upgrades cleanly | L |
| 12 | Advanced and future | Live collaboration, extensions, editable DOCX, web designer, AI-assisted design, hosted service | Scoped separately | XL |

Phase 2 is delivered in [slices](phase-2.md). Format Painter, paragraph borders and shading, right-to-left
text, custom linked styles and editor suggestions are deferred and not yet assigned to a phase.

Phase 3 is delivered in [slices](phase-3.md). Freehand drawing, polygons and curves, watermarks, page
borders, line numbering and ruler dragging are deferred and not yet assigned to a phase.

Phase 4 is delivered in [parts](phase-4.md).

Phase 5 is delivered in [parts](phase-5.md).

Phase 8 is delivered in [parts](phase-8.md). SQL reports from the server's database moved into it from
Phase 9.

Phases 9 and 10 are delivered in [parts](phase-9.md) and [parts](phase-10.md).

Release v0.1 (Studio only) can follow Phase 5, the MVP release follows Phase 8, and version 1 follows Phase 11.

## 5. Checks that apply to every phase

These are exit conditions, not a later stabilisation phase (§19, §20).

- Every component added is tested in the built application: insert, edit, undo, save, reopen, preview, PDF.
- Automated comparison of Design, preview and PDF, joined by server PDF from Phase 8. Page count and ink bounds must match.
- CI builds on macOS, Windows and Linux from Phase 0.
- Performance is measured from Phase 0 against the §20 targets.
- Keyboard-only use, light and dark themes and high-DPI display are checked per feature.

## 6. Requirements that need care

| Requirement | Concern | Proposal |
| --- | --- | --- |
| Open any Typst file visually (§13) | Arbitrary code can loop and branch, so not every output has one editable source position | Edit what maps cleanly. Show the rest rendered and protected |
| PDF password and signature (§16) | Typst does not provide these as far as known | A separate PDF post-processing step, checked in Phase 10 |
| Editable DOCX (§16) | A separate conversion layer | Phase 12 |
| HTML export (§16) | Typst support was experimental. Check the current release | Decide in Phase 7 |
| Installer under 30 MB, image under 100 MB (§20) | Indic and emoji fonts use much of the budget | Measure in Phase 0. Consider downloadable font packs |
| 50 renders per second (§20) | Leaves 80 ms of CPU per render on four cores | Measure in Phase 0 with the invoice sample |

## 7. Still needed from the product owner

- Who is working on it and how many hours a week. Dates cannot be estimated without this.
- Which documents matter first. The plan assumes GST invoices and business letters.
- Whether v0.1 should be released before the server exists.
