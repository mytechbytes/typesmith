# Phase 0 record

Checked on 23 December 2026, on an Apple Silicon Mac, with Typst 0.15.1 and Tauri 2.

## Exit criteria

| Criterion | Result |
| --- | --- |
| A handwritten `.typ` file opens | Passed in the app with `fixtures/handwritten.typ` |
| A paragraph is typed into on the page | Passed in the app. Click, type, wrap, new paragraph, symbols, Backspace |
| Unrelated source stays byte-identical | Passed. After saving, only the edited and the new paragraph differed |
| A 10-page document refreshes under 300 ms | Passed. About 205 ms from edit to screen in a debug build, 42 ms for layout and page output alone in release |
| Devanagari input works | **Partly checked.** Hindi text was inserted, shaped and saved. Typing with a Hindi keyboard or input method was not tried |

## Other measurements

| Item | Value | Target |
| --- | --- | --- |
| macOS app, installed | 64 MB | None |
| macOS app, zipped | 25 MB | Installer under 30 MB |

## Not yet checked

- Toolbar buttons, Source view, Export PDF, New and Open dialogs, the unsaved-changes prompts and Undo in the running app. Automated clicks on buttons did not register while the window was in the background. Undo and PDF output are covered by engine tests.
- The CI workflow. The repository has no remote.
- Windows and Linux.

## Known limits of the prototype

- No text selection on the page, and one document at a time.
- Text produced by code, or changed by rules such as upper case, is edited in Source view.
- The caret position on an empty line is estimated, and right-to-left text is not handled.
- Typst packages are not loaded yet.
- Hindi text uses whichever system font Typst finds. A server would need a bundled font to give the same output.
