# Phase 4: Tables

Delivered in parts. Parts 1 and 2 were built together.

| Part | Contents |
| --- | --- |
| 1 | Insert, type in cells, Tab and Enter, rows and columns, header and footer rows |
| 2 | Select cells, merge and split, sizing |
| 3 | Borders and formatting |
| 4 | Copy and paste with spreadsheets |

## Decisions

| Question | Decision |
| --- | --- |
| What a cell holds | Text and what goes in a line of it: formatting, paragraphs, links, emoji, indicators, pictures. No tables or containers yet. |
| Tables written by hand | A simple `#table` (plain cells, `table.header`, `table.footer`, `table.cell` spans) gets the table commands and is rewritten in the Studio's layout on the first change. Tables built by code are left to the Source view. |
| Spreadsheet checks | LibreOffice Calc now; Excel later. |

## Parts 1 and 2

- Insert Table: rows, columns, header rows, footer rows, width and look.
- In a cell: Tab and Shift+Tab move between cells, and Tab in the last one adds a
  row. Enter moves down. Shift+Enter breaks the line. Option+Enter starts a new
  paragraph. In a list, Enter and Tab keep their list behaviour.
- Cells are selected by dragging or Shift+clicking from one to another. Delete
  empties them; Shift+Enter moves up.
- Rows and columns: insert, delete, header and footer rows, repeating header.
- Merge and split cells.
- Sizes: table width, column width, row height, even columns or rows, fit to
  contents, and dragging the borders of the table holding the caret.
- Commands are in the bar above the page, the inspector and the Table menu.

### Checked

By automated tests and the Typst command line:

- Typing, Tab, adding, deleting, merging, splitting and sizing keep the document
  compiling.
- A long table repeats its header on the next page, and the PDF shows the header,
  merged cells and footer correctly.
- Editing cannot remove the brackets of a cell or cut a table in two.
- Keys in cells: Tab, Enter, arrows, Home, Backspace at the start, Delete with
  cells selected.

In the running app: the Insert Table dialog, typing, Tab, Shift+Tab, Enter,
Shift+Enter and Option+Enter, adding a row from the last cell, inserting and
deleting a column, deleting a row, adding a footer row, undo, selecting by
dragging, merging and splitting, dragging a column and a row border, saving and
reopening.

Cells cannot be merged across the header, body and footer.

### Not yet checked

In the running app: Row above, Row below, Column left, Delete table, Repeat
header, Shift+click, clearing cells with Delete, the inspector fields and
buttons, the Table menu beyond Insert Table, a table over two pages, and PDF
export from the app.

### Limits

- A row split across two pages can only be clicked on its first page.
- Clicking a repeated header on a later page puts the caret in the first one.
- Formatting several cells at once, and copying a block of cells, come in parts 3
  and 4.
- Borders can be dragged only in the table holding the caret.
