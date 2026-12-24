# Phase 5: data and reporting

Status: started 24 December 2026.

## Parts

| Part | Contents |
| --- | --- |
| 1 | Sample data, data explorer, `{{fields}}` |
| 2 | Formulas, parameters, rupee and date formats |
| 3 | Repeating table rows, totals, grouping |
| 4 | Conditional formatting and report bands |
| 5 | QR codes, barcodes and a sample GST invoice |

## Decisions

- Sample data is a JSON file beside the document, `<name>.data.json`.
- Calculations are written as simple spreadsheet-like formulas, not Typst code.
- The GST invoice uses made-up business details.

## Part 1

- A field is written as `#data-field("customer.name")`. The functions are added
  at the top of the document and read the JSON file, so the document also
  compiles with the Typst command line tool. Data is only printed, never run.
- On the page a field is one unit: the caret steps over it, and Backspace or
  Delete removes it whole.
- Typing or pasting `{{customer.name}}` makes a field. Copying one gives the
  braces back.
- The Data panel (Window > Data) lists the fields of the JSON, searches them,
  inserts one on click, reports missing ones, and changes or removes the
  selected one. The JSON can be edited there, loaded from a file or reloaded.
- A value that is not in the data prints as `{{path}}`.

## Limits

- An empty text value prints nothing, so its field cannot be clicked.
- Fields cannot be dragged onto the page.
- Keys containing a dot or other punctuation cannot be bound.
- One data file per document. Switching between samples means loading another.
- Repeating rows and totals are described under part 3.

### Checked

Automated tests, and in the running app: showing the panel, inserting a field
from it, typing `{{…}}`, a missing value, Backspace removing a whole field,
undo, reload after the data file changed, save, and compiling the saved file
with the Typst command line tool.

Not yet tried in the app: editing and saving the JSON in the panel, loading a
JSON file, changing or removing a field with the panel buttons, search, fields
in headers and table cells, PDF export and Save As to another folder.

## Part 2

- Formulas: `+ - * / %`, comparisons, `and`, `or`, `not`, and `inr`, `number`,
  `round`, `date`, `days`, `adddays`, `if`, `default`, `upper`, `lower`, `trim`.
  Type `{{inr(price * quantity)}}` or use the Formula box in the Data panel.
- Only these can run. A formula is turned into calls to fixed functions.
- `inr` gives ₹1,23,456.00, rounding halves away from zero.
- Dates in the data are written `2026-12-23` and print as `23/12/2026`;
  `date(due, "dd mmm yyyy")` changes that.
- A missing value counts as zero or empty, and the result is marked `*`. The
  mark can be turned off for each document. A plain field still prints `{{path}}`.
- A formula that cannot be worked out, such as a division by zero, prints as
  typed.
- Parameters have a name, a type and a default, kept in the document. A value
  of the same name in the data replaces the default.
- `<name>.schema.json` beside the document checks the data. References to other
  files or addresses are not fetched.

Checked by automated tests of the formulas, formats, parameters and schema.
Also in the running app: typing formulas, rupee and date output, the `*` mark
and turning it off, a schema problem in the panel, saving a parameter, and
compiling the saved file with the Typst command line tool.

Not yet tried in the app: the Formula box, changing a parameter's type, loading
a schema through the dialog, and PDF export.

## Part 3

- Put the caret in a body row, choose the list under Repeating rows in the
  inspector and press "Repeat this row". The row is then printed once for each
  item. In it, `{{item.name}}` reads the item and `{{index}}` counts from 1;
  picking a value of the list in the Data panel writes the `item.` form.
- Totals: `sum`, `avg`, `min`, `max` as `sum(items.price)` or
  `sum(items, item.quantity * item.price)`, `count(items)`, and
  `running(item.price)` within the rows. Exact values are added, then rounded.
- Grouping is by one field, with an optional second. Each level can have a
  heading row and a subtotal row. In them `group.key` is the value grouped by,
  `parent.key` the outer one, and `sum(group.price)` totals that group.
- Groups appear in the order their first item does. Items are not sorted.
- An empty list shows one row reading "No items", which can be changed.
- The heading row of the table repeats on every page, and the footer can hold
  the grand total.
- In the file the repeating rows are one `..dc-rows(…)` argument of the table,
  with the cells written as usual.

### Limits

- One repeating block per table, over one list. Lists within items cannot
  repeat, though they can be totalled with `sum(item.lines.price)`.
- Cells cannot be merged down into or out of the repeating rows.
- Headers and footers of the page cannot hold repeating rows.
- A field on the page maps to the template, so clicking any copy of a row edits
  the one row.
- Copying a table with repeating rows copies its cells once, without the
  repetition.


### Checked

Automated tests of repeating, both grouping levels, the empty list, exact
totals, shading, a list running over several pages, deleting rows and documents
made with the part 2 build. In the running app: typing fields into a row,
repeating it, grouping by one field with headings and subtotals, typed subtotal
and grand totals, save and reopen, Stop repeating and undo, and compiling the
saved file with the Typst command line tool.

Not yet tried in the app: a second grouping level, a custom empty message,
`count`, `avg`, `min`, `max` and `running`, a multi-page list and PDF export.

## Part 4

- A condition is a formula that comes to yes, such as `status = "paid"`. It is
  chosen from lists (field, comparison, value) or typed.
- In a table: colour the text or fill the background of selected cells or whole
  rows, or leave a row out. In repeating rows it is worked out for each item.
  Rows left out are listed in the inspector with "Always show".
- Elsewhere: "Show only when" applies to whole paragraphs, including one that
  holds a component. The list under it changes or removes a condition, also
  while the paragraph is not showing.
- Watermark: large faint text across every page, always or only when a
  condition holds.
- A table footer now prints once, after the last row. "Repeat footer" prints it
  on every page. Tables written by earlier builds still repeat it until the
  switch is turned off.

### Report bands

| Band | In TypeSmith |
| --- | --- |
| Title, summary | Content before and after the tables; a footer printed once |
| Page header and footer | Headers and footers |
| Column header and footer | Table header, table footer with "Repeat footer" |
| Detail, group header and footer | Repeating rows |
| Background | Watermark, page fill |
| No data | The empty message of repeating rows |

### Limits

- One colouring condition and one "leave out" condition per cell or row.
- Header rows cannot be left out, nor rows joined to others by merged cells.
- Copying a cell keeps its fill condition but not its text colour condition.
- Headers and footers of the page cannot hold conditions.
- There is one watermark, with fixed size, angle and colour.

### Checked

Automated tests of colouring, rows left out (plain and repeating), shading with
them, the footer on several pages, conditional paragraphs and the watermark. In
the running app: showing a paragraph only when a value matches, leaving out a
zero discount row, red text for large amounts in repeating rows, the watermark,
save and reopen, "Always show" with undo, and compiling the saved file with the
Typst command line tool.

Not yet tried in the app: fill colour, applying to selected cells only,
"Always show" for a row, "Repeat footer", a watermark with a condition,
changing a paragraph's condition and PDF export.

## Part 5

**Codes.** Insert › QR code or Barcode (Code 128) puts a code at the caret. In
the inspector it holds fixed text, or a field or formula, and has a size in
centimetres; its corners can be dragged. Codes are drawn by the open-source
package tiaoma 0.4.0 (MIT and BSD-3-Clause, built on Zint), which the engine
carries in `crates/engine/vendor/tiaoma`. A `tiaoma` folder is written beside a
document that uses a code, so the Typst command line tool compiles it too.
Where the value is empty, over 1000 characters, or not fit for Code 128, a
dashed box stands in its place.

**Formulas.** `words(amount)` writes an amount in the Indian way, and
`tax(items, taxable, rate, parts)` adds up tax worked out on each rate's total
and rounded to the paisa.

**Sample.** "Sample GST invoice" saves an invoice, its data and the drawing
package where you choose. All names, numbers and the UPI ID are made up. CGST
and SGST apply when the two states match, IGST otherwise; the total is rounded
to the rupee with a round-off line. It has amount in words, a UPI payment QR
code and a summary by HSN code and rate.

Limits: the HSN summary rounds tax row by row, so its sum can differ from the
invoice's tax by a few paise. Copy and paste does not carry a code. The states
are compared as text, so they must be spelt the same.

### Checked

Automated tests of placing, changing and removing codes, amounts in words, tax
per rate, and the invoice's figures against totals worked out separately, both
within a state and across states. In the running app: making the sample,
resizing its QR code, inserting, selecting and deleting a barcode, and compiling
the saved file with the Typst command line tool.

Not yet tried: scanning the codes with a phone, dragging a code's corners,
editing what a code holds in the inspector, the invoice across states in the app
and PDF export.
