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
