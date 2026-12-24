# Phase 7: references, review and output

Delivered in parts: references, citations, comments, tracked changes, proofing
and views, output and help. References comes in two slices.

## Part 1, slice 1: contents, footnotes and endnotes

The References tab inserts a table of contents, footnotes and endnotes. The
References panel lists them: a list's title and heading levels, and each note's
text, can be changed, and any of them removed. Lists of figures and of tables
are added from the panel. Contents and footnotes are Typst's own `outline` and
`footnote`. Typst has no endnotes, so the first one adds two small functions at
the top of the document and a Notes list at its end; removing the last endnote
takes them away again unless they have been edited. Backspace or Delete beside a
note removes all of it.

Limits: only calls written this way are listed, so a `footnote` or `outline`
with other settings stays in Source view. Endnotes are listed once, at the end
of the document, or wherever `#dc-endnotes()` is moved to.

### Checked

Automated tests of inserting, changing and removing lists and notes, adding and
taking away what endnotes need, undo, and that the results lay out.
In the running app, on a short report: inserting contents, a footnote and an
endnote, typing their text in the panel, renaming the contents, removing the
endnote, undoing, saving and compiling with the command line tool.

Not yet tried in the app: lists of figures and tables, choosing heading levels,
removing a note with Backspace, and a report of several pages.

## Part 1, slice 2: captions, bookmarks, cross-references and numbering

A table gets a caption in its settings; pictures already had one. The References
panel adds a bookmark at the caret, renames it with every reference to it, and
removes it with them. A cross-reference points to a heading, captioned figure or
table, or bookmark, and shows its number, page or title; a bookmark has only a
page. Labels are made when something is first referred to. Headings can be
numbered, and figures and tables counted through the document or by chapter.
Referring to a heading's number turns heading numbering on. A captioned table is
a `figure` written around the table, and is allowed to break across pages.

Limits: the page is written with the English word "page". References whose label
is gone are marked in the panel, and the page does not update until they are
removed or the label restored. Equations cannot be referred to. A figure written
by hand that is neither a picture nor a table can be referred to only if it is
not wrapped in other calls.

### Checked

Automated tests of captions, the three kinds of reference across chapters,
turning numbering on and off, renaming, removing, and labelled pictures. In the
running app: captioning a table, referring to its number, numbering by chapter,
adding a bookmark, saving and compiling with the command line tool.

Not yet tried in the app: page and title references, renaming and removing a
bookmark, a captioned picture, a broken reference, and a table long enough to
break across pages.

## Part 2: citations

The Sources panel (Citations on the References tab) keeps a document's sources
in a file beside it: a new one is Hayagriva YAML, an imported BibTeX file stays
BibTeX. Sources are added and edited with a form; saving rewrites only the
fields that changed. Citing a source writes Typst's `cite`, with a page and the
author in the sentence if wanted, and the first citation adds the list of works
at the end. The list's style is chosen from IEEE, APA, Chicago, MLA, Harvard and
Vancouver. A cited source cannot be removed. Importing into existing sources
adds those with new keys; BibTeX is converted when added to YAML, but YAML is
not added to BibTeX.

Limits: the file must sit beside the document. The form edits one journal or
book title, volume and issue; richer records are kept as written. `@key`
citations typed by hand print but are not listed. The list of works goes with
the last citation, unless it was moved or edited, or something else cites.

### Checked

Automated tests of reading and changing both formats, adding, removing and
merging records, the first citation bringing its list, and every style laying
out.

In the running app: added a source, cited it with a page, changed the style to
APA, edited the title, saved, compiled the document with the Typst command line,
removed the citation and undid it.

Not yet tried in the app: importing a file, a BibTeX library, removing a source,
the author-in-sentence form.

## Part 3: comments

Comment on the Review tab marks the selected words, or the spot at the caret.
Commented words are tinted on the page; clicking them opens the Comments panel,
where a thread can be answered, edited, resolved, reopened or deleted. Comments
are signed with a name asked for once on this computer, and dated.

They are kept in the `.typ` file as block comments around the words, so they are
never printed and the PDF holds no review data. Anyone given the `.typ` file can
read them; "Save a copy without comments" writes one without.

Backspace and Delete step over a comment's marker. Deleting the commented words
leaves the comment on the spot. Comments cannot be placed inside raw text or
code. Copying words in the app does not copy their comments.

### Checked

Automated tests that the page lays out identically with and without comments,
and of replying, resolving, deleting, undo and editing beside a marker.

In the running app: commented on a selected word, saw it tinted and listed, saved
and compiled the file with the Typst command line.

Also replied, resolved, showed resolved threads, reopened, and opened a thread by
clicking the tinted word.

Saved a copy without comments: the copy had none and the original kept it.

Not yet tried in the app: deleting a comment and Backspace beside a marker (both
have automated tests).

## Part 4: track changes

Track Changes on the Review tab records text that is typed, deleted, replaced or
pasted. Added words are underlined in green; a red mark shows where words were
deleted, and the Changes panel says which. Each change, or all of them, can be
accepted or rejected. The switch is kept in the document, so the next person to
open it is tracked too. Changes are signed with the same name as comments.

In the `.typ` file, added text sits between two block comments and deleted source
is kept inside one. The printed page is therefore always the text with every
change accepted, and the PDF holds no review data. Exporting says how many
changes are waiting. Rejecting puts back exactly what was there. A clean copy
accepts everything and drops comments.

Not tracked: formatting, tables, pictures and other commands, and text typed in
Source view. An edit is refused where its markers would be what keeps two pieces
of markup apart. Anyone given the `.typ` file can read deleted text.

### Checked

Automated tests: rejecting restores the original and accepting gives the plain
result, for typing, Backspace, Delete and Enter at every position of a sample,
and for long runs of mixed edits.

In the running app: switched tracking on, typed a word, replaced another, saw the
marks and the list, rejected one change, accepted the rest, switched tracking off
and saved. The file held exactly the expected text.

Not yet tried in the app: Backspace while tracking (covered by automated tests),
opening a change from the page, and the notice on export.

## Part 5: proofing and views

Built in slices. This first one checks the document; review tools, views,
rulers and guides, and read aloud follow.

- Spelling and grammar are checked offline by Harper (English only), in a chosen
  dialect. Only prose is read, never code, formulas or comments. A suggestion is
  offered only where applying it would not disturb markup.
- Doubled words are reported by our own check as well.
- Words can be ignored until the app is closed, or added to a dictionary kept by
  the app.
- Accessibility: missing document title, skipped heading level, picture without a
  description, table without a header row, link named "here".
- Word count, for the document and the selection, is in the status bar.
- Harper brings a machine-learning library with it, which makes the program
  larger and the first build slower.

In the running app: saw the findings and marks, applied a spelling suggestion,
removed a doubled word and saved. The file held the expected text.

Not yet tried in the app: Ignore, the dictionary, changing the dialect, and the
count of a selection.

### Review tools

- Previous and next comment move through open comments by place, going round.
- With more than one author, both panels can show one author's comments and
  changes. Accept and reject then act on the shown changes only.
- Show Markup hides or shows comment and change marks on the page.
- Viewing mode refuses every request that could change a document, and makes the
  Source view read-only. Editing controls stay visible and say why nothing
  happened. The mode is not remembered between runs.

In the running app: stepped through two comments, filtered by author, hid the
marks, tried to type in both views while viewing and saved. The file was
unchanged.

Not yet tried in the app: Previous, and accepting one author's changes (covered
by an automated test).

### Reading and page views

- Reading view shows the finished pages in one column; print preview shows whole
  pages side by side with their numbers. Neither has editing tools, nothing can
  be changed while they are open, and Escape closes them.
- Fit Page shows a whole page. Side by Side places pages next to each other while
  editing, as many as fit at the current zoom.
- The navigation pane is the Document Structure panel, now also on the View tab.

In the running app: fitted a page, showed three pages side by side, opened print
preview and reading view and closed them.

Not yet tried in the app: the Structure button, the size buttons inside the two
views, typing with pages side by side, and the View menu entries.

### Rulers, guides and grid

- Rulers in centimetres, measured from the page's edge, follow the page the
  caret is on. Dragging their markers sets the section's margins and the
  paragraph's left, right and first-line indents. Indent markers are hidden in
  tables, and in multi-column text they are measured from the page margins.
- Guides are pulled from a ruler onto the page, moved by dragging and removed by
  dragging off the page. They are remembered by the app for each file.
- The grid is 0.25, 0.5 or 1 cm. Neither grid nor guides print.
- With Snap on, resizing pictures, shapes, codes and table columns, and dragging
  ruler markers, settle on a nearby grid line or guide.

In the running app: dragged the left indent and left margin, pulled a guide,
resized a rectangle onto it and saved. The file held exactly those values.

Not yet tried in the app: moving and removing a guide, the other markers, table
borders, other grid spacings and the View menu entries.

Known limit, from before this work: a shape written by hand without a `stroke`
setting is not selectable on the page.

### Read aloud

- Read Aloud speaks the selection, or else the whole document, with the system's
  voice. Only printed words are spoken. The button, or the status bar, stops it,
  as does switching documents.
- Latin text uses the English chosen for spelling; other scripts are left to the
  system to choose a voice.
- A system without speech support says so.

In the running app: started reading, saw it finish by itself, started again and
stopped it. The sound itself has not been checked by ear, and reading a
selection has not been tried in the app. Windows and Linux are untried.

### Tool search

- A search box at the end of the tab row (also View → Search Tools, ⌘⇧P) lists up
  to ten buttons and menu items with where each one lives, and runs the one
  chosen. Ribbon controls such as font size are shown and focused.
- Items that need a document, or arrive in a later phase, are listed greyed.

In the running app: searched, applied a style, reached the font size control,
ticked Keep with next on another tab, saw Print greyed, and jumped to the box
with the shortcut. The View menu entry has not been tried.

## Part 6: output and help

- File → Export (⌘E) writes PDF, PDF/A-2b, PDF/A-3b, PNG, JPEG or SVG, for all
  pages or some (`1-3, 5`). PNG and JPEG are 72, 150 or 300 dots per inch.
  Several page pictures become numbered files, or one ZIP. Numbered files never
  overwrite existing ones.
- Print (⌘P) writes a PDF to the app's cache and opens it in the system's viewer.
- Help → Getting Started is a built-in guide with the keyboard shortcuts.
- Review data is not printed, so no output carries it; tracked changes appear as
  accepted.

A PDF of selected pages has no accessibility tags. A document that PDF/A does not
allow is refused with Typst's message.

In the running app: exported pages 2–3 as PNG at 150 dpi, exported PDF/A-2b,
opened the guide and printed to Preview. Covered only by automated tests: JPEG,
SVG, ZIP, PDF/A-3b and page selection in a PDF. The PDF/A files have not been
checked with a validator. Windows and Linux are untried.

### HTML, DOCX and XLSX: investigation

Tried with Typst 0.15.1 (HTML export is marked incomplete) and LibreOffice.

- HTML keeps headings, contents, text styles, lists, tables, footnotes,
  references and equations. It drops page setup, headers, footers, page breaks,
  alignment, grids, spacing, shapes, placed items and, in the test, text colour.
  The GST invoice keeps its text and tables but not its layout or QR code.
- DOCX has no route in Typst. Converting that HTML with LibreOffice kept one
  table and some headings, and lost footnotes and equations.
- XLSX has no route in Typst. Converting the HTML puts the whole document into
  a sheet; a useful export would write chosen tables or data instead.

All three are deferred: HTML is left out for now, DOCX goes with the editable
DOCX work in Phase 12, and XLSX will later export chosen tables or data.
