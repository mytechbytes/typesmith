# Phase 2 record

Phase 2 is delivered in slices:

1. Selection, keyboard and clipboard
2. Character formatting and fonts
3. Paragraphs and lists
4. Styles, find and replace

## Decisions

| Topic | Decision |
| --- | --- |
| Scope | What a multi-page letter needs comes first. The extras below are deferred |
| Fonts | A small bundled set with a Devanagari font, plus installed fonts marked as possibly not matching on a server |
| Pasting from other applications | Keeps headings, bold, italic, underline, links and lists. Tables and images come with their own phases |

Deferred from §5.2: Format Painter, paragraph borders and shading, right-to-left text,
custom linked styles and editor suggestions.

## Slice 1: selection, keyboard, clipboard

- Select by dragging, Shift with arrows or a click, double click for a word, triple click for
  a paragraph, and Select All.
- Move and delete by word, line and document.
- Typing, Enter, Backspace and Delete act on the selection. Code and comments inside it stay.
- Cut, Copy and Paste keep headings, lists, bold, italic, underline and links.
  Paste Text drops formatting.

### Checked

Automated tests cover range deletion, the clipboard conversion and selection geometry.

In the running app: dragging, double click, extending with Shift, Select All, typing over
a selection and Undo.

### Not yet checked in the running app

- Cut, Copy, Paste and Paste Text, by menu, ribbon or shortcut.
- Pasting from Word and from a web page.
- Triple click, word and line movement, and Backspace over a selection.
- Select All in Source view and in the Properties fields.

### Limits

- Code in a selection is not copied.
- Copy keeps only the formatting listed above, so colours and fonts set in source are lost.
- A selection is not extended by dragging past the edge of the window.

## Slice 2: character formatting and fonts

- Font, size, bold, italic, underline, strikethrough, overline, superscript, subscript,
  text colour, highlight, character spacing, weight, language, change case and clear formatting.
- Applies to the selection, or to the word at the caret.
- Shortcuts in a Format menu for bold, italic, underline, size and clearing.
- Noto Sans and the Noto Devanagari fonts ship with the app (8 files, 3.5 MB).
  Installed fonts are listed separately because a server may not have them.
- Copying inside TypeSmith keeps the new properties.

### Checked

Automated tests cover applying, removing and merging formatting, code and handwritten
arguments being kept, every property rendering and reading back, refusal of values that
are not plain data, and the bundled fonts.

In the running app: bold, italic and size from the menu, underline, highlight and clear
formatting from the ribbon. After clearing, the file was back to its original bytes.

### Not yet checked in the running app

- The font, size, case, spacing, weight and language lists, and both colour pickers.
- Strikethrough, overline, superscript and subscript buttons.
- Formatting shortcuts pressed on the keyboard.

### Limits

- With nothing selected and the caret outside a word, formatting asks for a selection.
  It does not set the style for text typed next.
- Bold that comes from a heading or from a rule in the source cannot be switched off here.
- Formatting works in Design view only.

## Slice 3: paragraphs and lists

- Align left, centre, right and justify; line spacing; space before and after.
- Left, right, first-line and hanging indents.
- Keep lines together, keep with next and page break before.
- Bulleted, numbered and multilevel lists, with restart and continue numbering.
- Enter starts the next list item and, on an empty item, ends the list. Tab and Shift+Tab
  change the level.
- Show formatting symbols: spaces, line breaks and paragraph ends.
- Indents are in centimetres and spacing before and after in points.

Settings are written as `block`, `pad`, `align` and `par` calls around the paragraph, and
lists as `-` and `+` markup. A change is refused if it would alter the words, lose a comment
or break the source.

### Checked

Automated tests cover every setting applying, reading back and coming off, handwritten
arguments and wrappers being kept, list conversion, levels, numbering, page breaks and
typing into new list items.

In the running app: bulleted and numbered lists, Tab, Enter, centring, left indent, page
break before and formatting symbols, with the saved source inspected.

### Not yet checked in the running app

- Justify, align right, line spacing and space before and after.
- Right, first-line and hanging indents, keep lines together and keep with next.
- Restart and continue numbering, Shift+Tab and the alignment shortcuts.

### Limits

- A change applies to whole paragraphs. A list takes alignment, spacing and indents as a whole.
- A wrapper holding more than one paragraph, or a rule, is treated as opaque: settings are
  added around it and the ones inside it are not shown.
- Wrappers that are rewritten are written compactly, whatever their earlier layout.
- Line spacing is shown as a multiple of Typst's default.
- Paragraph settings work in Design view only.

## Slice 4: styles, find and replace

- Styles: Normal, No Spacing, Title, Subtitle, Heading 1–6, Quote, Caption, Code and your own.
- Modify a style to update everything that uses it, base one style on another, or make a new
  style from the selection.
- Enter at the end of a styled paragraph starts a Normal one.
- Find, Replace and Replace All, with match case, whole word and regular expressions, and
  Go to page. In Source view, Find opens the editor's own search.

Definitions are Typst rules in a block marked `// styles:begin` and `// styles:end` at the
top of each document, so a file renders the same on its own. A style is applied by wrapping
the paragraph in `#style-name[…]`; headings keep their `=` markers. If the block is edited by
hand, styles can still be applied but are not rewritten.

### Checked

Automated tests cover every built-in style applying and undoing, restyling, inheritance,
making a style from a selection, hand-edited blocks, refusal of values that are not plain
data, searching words but not code, and replacing as one undo step.

In the running app: applying Title, modifying it, a new style from a selection, finding,
stepping between matches and Replace All, with the saved source inspected.

### Not yet checked in the running app

- The style list itself, which the test tool cannot open; styles were applied from the menu.
- Single Replace, the search options, Go to page and Find in Source view.
- Basing a style on another from the dialog.

### Limits

- Styles apply to whole paragraphs. A list item cannot be a heading.
- Character-only and linked styles are not included.
- Normal changes text properties only; page and paragraph setup come with Phase 3.
- Copy and paste does not carry a paragraph's style.
- A match cannot span two paragraphs, and matches that cross code are skipped when replacing.
- Find works on the words as written, not on text produced by code.

## Exit test: a letter written in Design view

Phase 2 is done when a multi-page letter can be written using only Design view. The test has
been run and passed: a two-page letter.

### Covered

Title, a right-aligned date, address lines with line breaks, salutation, a justified
paragraph with a bold word, headings, a bulleted list with a nested point, a page break, a
Hindi sentence and characters that are markup in Typst (`#`, `*`, `@`, `_`, `[ ]`).

### Found and fixed

- After an aligned paragraph, Enter put everything that followed inside the same wrapper, and
  Align Left could not undo it. Each paragraph now gets wrappers of its own.
- Tab did nothing on a new, empty list item.

### Second run

The numbered list, correcting a word, the sign-off, Replace, Replace All, undo and redo, with the
saved source and a two-page PDF inspected. This found that a list could not be started on an empty
line; fixed.

The slices above still list features not tried in the running app.

### Noticed

- At 100% an A4 page is wider than the space between the panels in the default window, and
  there was no Fit Width. It was added in Phase 3.
