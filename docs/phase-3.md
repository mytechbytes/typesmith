# Phase 3 record

Phase 3 is delivered in slices:

1. Page setup
2. Headers, footers, page numbers and sections
3. Images, with selection, resizing and the property inspector
4. Layout and shape components
5. Inline components: badges, checkboxes, symbols, emoji and links

## Decisions

| Topic | Decision |
| --- | --- |
| Order | Page setup first, since page size and margins affect everything placed later |
| Scope | Common items first. The extras below are deferred |
| Pictures | Copied into an `assets` folder beside the document |
| Units | Centimetres for page sizes and margins |

Deferred: freehand drawing, polygons and curves, watermarks, page borders, line numbering and
ruler dragging. The inspector's Data tab arrives with data in Phase 5.

## Slice 1: page setup

- Page Setup, from Layout or the Format menu: paper or a custom size, orientation, the four
  margins, columns and the gap between them, and page colour.
- Page Break, from Layout, the Format menu or Cmd+Return. Backspace after a break removes it.
- Fit Width, from the View menu or the status bar.

The settings are one `#set page(...)` rule at the start of the document, with
`#set columns(gutter: ..)` for the gap. Arguments the Studio does not own, such as a
handwritten header, are kept. If code computes a setting the dialog does not open.

### Checked

- Engine tests for reading and writing the rule, custom sizes, handwritten arguments, and page
  breaks around wrappers, headings and lists.
- In the app: Fit Width, a page break in the text and at the end, typing on the new page, and
  setting a margin, columns and a page colour, then the saved source.

### Not yet checked in the app

- Paper, orientation and custom size, since background control cannot open dropdowns.
- Choosing another page colour, the column gap, Cmd+Return and Backspace after a break.

### Limits

- One setup for the whole document. Separate sections come with slice 2.
- Page borders, watermarks and line numbering are deferred.

## Slice 2a: headers, footers and page numbers

Decided for slice 2: headers and footers are edited on the page, and the slice comes in two
parts, with section breaks in the second.

- Double-click the top or bottom margin, or use Insert or the Format menu. Double-click the body,
  press Escape or choose Close to return.
- A different first page, and different odd and even pages.
- Page number and page count, in five number formats.

The content is ordinary markup bound to names between `// header:begin` and `// header:end`, with
one `#set page(header: .., footer: ..)` rule. A block changed by hand is left alone.

### Checked

- Engine tests for the variants on their own pages, editing and alignment inside the brackets,
  page numbers, page setup beside headers and a handwritten block.
- In the app: typing in the header and footer, right alignment, "Page 1 of 2", a different first
  page, double-clicking in and out, and the saved source.

### Not yet checked in the app

- Different odd and even pages, other number formats, Remove all and Escape.
- Formatting text in a header, and the Insert tab buttons.

### Limits

- A header sits in the top margin, as in Typst, so a tall one needs a larger margin. It does not
  push the body down by itself. The same holds for footers.
- Named styles and page breaks cannot be used in a header or footer.

## Slice 2b: section breaks

- Section Break, from Layout or the Format menu. Backspace just after one removes it.
- Page Setup applies to the section the cursor is in: paper, orientation, margins, columns, page
  colour, and whether page numbers start at 1 again.
- A section follows the one before it until it has its own settings. Setting them back to match
  links it again.
- Headers and footers have "Same as previous". Turning it off copies them for this section.

A section is a block between `// section:begin` and `// section:end`: a page break, the
`#set page(..)` rules that differ, its own headers if it has them, and a label that marks where
it starts. A block changed by hand is left alone.

### Checked

- Engine tests for one new page per break, removal, inherited and separate page setup, and
  headers per section with their own first page.
- In the app: a section break, a different left margin, numbering restarted, a header unlinked
  and edited, and the saved source.

### Not yet checked in the app

- Turning "Same as previous" back on, orientation and paper per section, and Backspace after a
  break.

### Limits

- A section always starts on a new page. There is no continuous section break.
- Page Count shows the last page number of the document, so it is wrong in a section that comes
  before one that restarts numbering, and after a restart counts only from there.
- Page borders are deferred.
