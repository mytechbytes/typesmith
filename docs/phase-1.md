# Phase 1 record

Checked on 23 December 2026, on an Apple Silicon Mac, in a debug build of the app.

## Exit criteria

| Criterion | Result |
| --- | --- |
| Existing Typst files open, edit and save without loss | Passed with a small CRLF file. After a title change and save, the only difference was the added line, with CRLF kept. Byte preservation is also covered by engine and workspace tests |
| Errors show file, line and column | Passed for an error in the open document. The page kept the last good version and was locked until the error was undone |

## Checked in the running app

- New document, tabs, reopening from the recent list, Save, Close.
- Design and Source views stay in step in both directions.
- Undo and Redo, document outline, title property, Diagnostics panel.
- An unsaved document came back after the app was killed.
- The unsaved-changes prompt: Cancel and Discard.
- The Save As panel opens. It was cancelled.
- Light and dark themes, collapsing the ribbon.

## Automated tests

21 Rust tests and 9 interface tests pass. Clippy, rustfmt and the TypeScript check are clean.

## Not yet checked

- Open dialog, Export PDF, Save All, Close Others and Close All.
- Save from the unsaved-changes prompt, and the prompts shown when quitting.
- The prompt for a file changed by another program. The check behind it is covered by a workspace test.
- Docking, floating, resizing and hiding panels, and zoom.
- The cursor position after changing a property, which was fixed during testing.
- Errors inside included files.
- The CI workflow, Windows and Linux.
- Typing with a Hindi keyboard or input method.

## Known limits

- No text selection on the page. Ribbon commands for later phases are shown disabled.
- Typst packages are not loaded, so a document that imports one shows errors and is edited in Source view.
- Files must be UTF-8.
- "Document Structure" is cut short in a narrow side panel.
- The interface bundle is over 500 kB and is not split.
