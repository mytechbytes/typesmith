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
of the document, or wherever `#dc-endnotes()` is moved to. Lists of figures and
tables stay empty until captions arrive in the next slice.

### Checked

Automated tests of inserting, changing and removing lists and notes, adding and
taking away what endnotes need, undo, and that the results lay out.
In the running app, on a short report: inserting contents, a footnote and an
endnote, typing their text in the panel, renaming the contents, removing the
endnote, undoing, saving and compiling with the command line tool.

Not yet tried in the app: lists of figures and tables, choosing heading levels,
removing a note with Backspace, and a report of several pages.
