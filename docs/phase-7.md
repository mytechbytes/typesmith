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
