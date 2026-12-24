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

- A field is written as `#data-field("customer.name")`. The function is added at
  the top of the document and reads the JSON file, so the document also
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
- JSON Schema and typed parameters come in part 2, repeating lists in part 3.

### Checked

Automated tests, and in the running app: showing the panel, inserting a field
from it, typing `{{…}}`, a missing value, Backspace removing a whole field,
undo, reload after the data file changed, save, and compiling the saved file
with the Typst command line tool.

Not yet tried in the app: editing and saving the JSON in the panel, loading a
JSON file, changing or removing a field with the panel buttons, search, fields
in headers and table cells, PDF export and Save As to another folder.
