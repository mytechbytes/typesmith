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
