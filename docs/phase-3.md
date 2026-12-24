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
- Page numbers and counts follow Typst's page counter for each run of numbering: a section that
  restarts numbering is marked with `<page-restart>`, and Page Count gives the pages up to the next
  restart. This also corrects the header of a restarted section's first page.
- Page borders are deferred.

## Slice 3a: pictures

Decisions: a picture sits in a line of text or as its own paragraph (no floating or placed
pictures); inserting into an unsaved document saves it first; the property inspector comes next,
as slice 3b.

- Insert Picture and Insert Picture in Line, from the Format menu; Picture on the Insert tab. The
  file is copied into `assets` beside the document. The same file is kept once, and a different
  one with the same name gets a number. Save As to another folder copies the pictures along.
- Click a picture to select it. Drag a corner to resize, within the page width; the size is kept
  in centimetres and the proportions stay.
- The picture bar switches between in a line and on its own line, aligns left, centre or right,
  resets the size and removes. The ribbon's alignment buttons also act on a selected picture.

The Studio edits a picture only when it can read the whole expression: `image` with `width` and
`alt`, optionally inside `figure` with a caption, `align` or `box`. Anything else is shown but
left to Source view.

### Checked

- Engine tests for insert, change, remove and Backspace, pictures in a line, captions, and
  expressions the Studio should leave alone. A workspace test for copying and moving assets.
- In the app: selecting, resizing by a corner, centring, removing from the bar, undo and the
  saved source. The file chooser opens.

### Not yet checked in the app

- Choosing a file in the chooser, so inserting from start to finish, including into an unsaved
  document.
- Backspace and Delete on a selected picture, and pictures in a line or in a header.

### Limits

- No floating or placed pictures, so text does not wrap beside one.
- Pictures cannot be pasted or dropped onto the page.
- Removing a picture leaves its file in `assets`.

## Slice 3b: property inspector

Decisions: the inspector describes pictures and text, and pictures get frame styles now.

- The Properties panel has Design and Styles tabs.
- Picture, Design: width and height in cm, mm, inches, points or percent, in a line or not,
  alignment, space before and after, caption and alternative text.
- Picture, Styles: border width, colour and line style, corner radius, padding and background.
- Text, Design: alignment, indents, spacing and pagination, with the document's title and author
  below. Text, Styles: paragraph style, font, size, weight, colour, character spacing, italic,
  underline and strikethrough.
- A caption typed here prints as typed. One that already has formatting is edited as Typst markup.

### Checked

- Engine tests that every picture setting is written, read back and rendered, and that a setting
  which would break the source is refused. Tests for lengths, proportions and caption escaping.
- In the app: a caption, a border, the saved source, reading it back and the Text tabs shown.

### Not yet checked in the app

- Height, changing units, corner radius, padding, background, spacing, alternative text and the
  Text tab controls.

### Limits

- No rotation, minimum or maximum size, or vertical alignment.
- Typst has no picture opacity.
- Width and height set together crop the picture to fill them.
- Line spacing is still set from the ribbon. The Data tab arrives with data in Phase 5.

## Slice 4a: containers, columns, divider and spacer

Decisions: the core set comes first (stack, grid, list tile, padding, alignment and positioned
content later); containers and layout in this part, shapes in the next.

- Container, Card, Columns, Divider and Spacer, on the Insert tab and in the Format menu.
- Text inside a container or column is edited as anywhere else, including Enter and formatting.
- The inspector shows the settings of the component the cursor is in: size, padding, spacing,
  column widths and gap, border, corners and background.
- Remove takes the component away, with or without its text. Backspace just after a divider or
  spacer, or in an emptied container, removes it.
- A click below the last line, or the down arrow, reaches the empty paragraph at the end.

Each is one call (`block`, `grid`, `line`, `v`). One written differently by hand is left alone.

### Checked

- Engine tests for typing, splitting and formatting inside a container, adding and removing
  columns, settings, refusal of bad values, and removal.
- In the app: typing and Enter in a container, leaving it by clicking below, inserting a divider
  and columns, and the saved source.

### Not yet checked in the app

- Spacer, the settings other than width and padding, Remove with its text and the Insert tab
  buttons.

Checked later: inserting a card and typing in it, its width and padding, and removing it while
keeping the text. This found that a change to a card or columns left the cursor outside it, which
hid its settings; fixed.

### Limits

- A column or container emptied of text has nothing to click on until text is typed there.
- Named styles cannot be applied inside a component, and pages cannot be broken there.
- A component at the very start of a document can only be typed above in Source view.

## Slice 4b: shapes

Decisions: a shape sits on its own line or in a line of text, like a picture; shapes hold no text.

- Rectangle, Square, Circle, Ellipse and Line, on the Insert tab and in the Format menu.
- Click a shape or divider to select it. Drag a corner of a shape to resize: rectangles and
  ellipses in both directions, squares and circles evenly, lines along their direction.
- The bar and the inspector place it in a line or align it, set its size or a line's length and
  angle, and its border or line, corners and background.

### Checked

- Engine tests that every shape is placed, changed and removed, in a line too, and that a divider
  can be picked. Tests for resizing.
- In the app: inserting a rectangle and a circle, resizing the rectangle, selecting it again, the
  Insert tab buttons and the saved source.

### Not yet checked in the app

- The Styles tab, picking a divider and removing with Delete or Backspace.

Checked later: selecting an ellipse, a line and a rectangle in a line of text, and removing one
with the bar button. Square and ellipse display correctly.

### Limits

- No rotation, other than a line's angle, and no free placement over the page.
- A shape with no border and no background is invisible and cannot be clicked.
- A thin or steep line is selected within its bounding box.

## Slice 5: inline components

Decisions: all printable indicators; a searchable picker of every symbol and emoji Typst names;
Noto Color Emoji bundled, so output does not depend on the computer's emoji font.

- Link, Symbol and Emoji on the Insert tab; Badge, Checkbox, Radio Button, Progress, Status Dot
  and Rating in an Indicators group. All are in the Format menu too.
- A link or badge takes the selected text. The pickers keep a recently used row.
- The inspector sets a link's address, ticks a box or radio button, and sets a progress bar's
  amount and width, a rating's stars and each colour. Links and badges can give their text back.
- A checkbox, radio button, progress bar or status dot is selected by clicking it, and Backspace
  removes any indicator whole.
- The emoji font adds about 10.7 MB to the app and the repository.
- The ribbon now scrolls sideways in a narrow window instead of wrapping.

### Checked

- Engine tests that every indicator is drawn, changed and removed, that links and badges give back
  their text, and that emoji come from the bundled font. A test for the picker's search.
- In the app: inserting a checkbox, progress bar, rating, status dot, badge, emoji and link, the
  saved source, the Insert tab and ticking a box.

### Not yet checked in the app

- Symbol picker, recently used, radio button, the other inspector settings, clicking an indicator
  to select it, removal and the ribbon's sideways scrolling.

Checked later: emoji and indicators in a PDF made by Typst with the bundled fonts, the symbol
picker and its recently used row, and selecting and choosing a radio button. The picker's Cancel
button was out of view; it now stays at the bottom.

Some symbols still show as blank blocks in the picker, where the computer has no font for them.

### Limits

- A star rating is selected as text, not as one object.
- Indicators cannot be resized by dragging.
- Radio buttons are not grouped: choosing one leaves the others as they are.
- The picker shows 300 at a time; search finds the rest.
- Emoji names and search are in English only.

## Later checks

In the app: selecting a picture, removing it with the bar button and undoing; page number and page
count in a header, a section break with numbering restarted, and a PDF showing 1 of 1, then 1 of 2
and 2 of 2.

Not tried: the Delete and Backspace keys on a selected object, since the test tool could not send
them. Inserting a picture through the file chooser, since it could not type into it.
