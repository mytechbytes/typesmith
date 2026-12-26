# TypeSmith

A Typst-based document designer and report service. The `.typ` file is the document.
See the [delivery plan](docs/phase-plan.md); each phase has its record in `docs/`.

## Install

A release has TypeSmith Studio (the desktop designer), TypeSmith Server and
TypeSmith Server Manager, from the
[releases page](https://github.com/mytechbytes/typesmith-website/releases).
The macOS builds (Apple Silicon) are the ones that have been used most. Linux
builds have been tried briefly and Windows builds not at all.

The builds are not signed by a registered developer, so the system warns the
first time:

- **macOS:** drag the app to Applications and open it once. When it is refused,
  go to System Settings → Privacy & Security and choose Open Anyway.
- **Windows:** in the SmartScreen notice choose More info, then Run anyway.
- **Linux:** use the `.deb` or `.rpm` package, or make the AppImage executable.

Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## Build and run

Needs Rust 1.95 or later, Node.js 24, pnpm (`corepack enable`) and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm test
pnpm build
cargo test
pnpm desktop dev
```

To open a file at start, pass its full path to the built application.

## Layout

| Path | Content |
| --- | --- |
| `crates/engine` | Typst compilation, page and PDF output, source editing |
| `crates/workspace` | Open documents, saving and recovery |
| `crates/server` | The report server, [described here](docs/phase-8.md) |
| `manager` | TypeSmith Server Manager, a desktop app for running servers |
| `app/src` | Studio interface |
| `app/src-tauri` | Desktop shell |
| `fixtures` | Sample documents |

Apache-2.0. See [LICENSE](LICENSE). The bundled Noto fonts are under the SIL Open Font License;
see [their licence](crates/engine/fonts/LICENSE) and
[the emoji font's](crates/engine/fonts/NotoColorEmoji-LICENSE).
