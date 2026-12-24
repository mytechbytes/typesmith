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

## Part 3

- Select row, column, header, body, footer or table from the inspector.
- Fill, horizontal and vertical alignment and padding for the selected cells, or
  the caret's cell when nothing else is selected.
- Font, text colour, bold and the other text formatting from the ribbon apply to
  every selected cell, as one undo step.
- Borders: none, all, outer, inner, rows only, columns only, dark outer, and
  single edges with a chosen line style, thickness and colour.
- Alternate body rows can be shaded.
- New rows and columns, and split cells, copy the formatting beside them.
- Width and height are set as in part 2.

Checked by automated tests and the Typst command line, and in the running app:
selecting a row, the header, the body and the table; centring, bold and
highlight across cells; undo; alternate row shading; dark outer, columns only,
no borders and a single bottom edge; no fill; saving and reopening.

Not yet tried in the running app: choosing colours, the alignment, line and
thickness lists, padding, Reset, the other border presets and edges, selecting a
column or footer, and font and text colour across cells.

Limits:

- Shading alternate rows replaces a hand-written `fill` function of the table.
- A border on a cell next to a longer merged cell draws only along the shorter
  cell.

## Part 4

- Copy, cut and paste blocks of cells, with merged cells, fills, alignment,
  borders, column widths and bold, italic, underline, strike-through and text
  colour. Fonts and number formats stay behind: the displayed value is pasted.
- A block pasted over a table grows it where it does not fit, above the footer.
  One copied cell fills every selected cell.
- Cells pasted into ordinary text become a table. A single cell, or Paste without
  formatting, stays text.
- Esc picks the whole cell: arrows move, Shift extends, typing replaces, Enter,
  F2 or Esc goes back to the text.
- Right-click opens the cell commands.

Checked by automated tests, including HTML written by LibreOffice Calc, and in
the running app: picking a cell with Esc, moving with the arrows and extending
with Shift. Not yet tried in the running app: copy, cut and paste, and the
right-click menu. Excel has not been tried.

## Parts 1 and 2 limits

- A row split across two pages can only be clicked on its first page.
- Clicking a repeated header on a later page puts the caret in the first one.
- A table is at most 20 columns, so a wider paste is refused.
- Borders can be dragged only in the table holding the caret.
