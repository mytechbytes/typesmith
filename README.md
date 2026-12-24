# TypeSmith

A Typst-based document designer and report service. The `.typ` file is the document.
See the [delivery plan](docs/phase-plan.md) and the records for
[Phase 0](docs/phase-0.md) and [Phase 1](docs/phase-1.md).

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
| `app/src` | Studio interface |
| `app/src-tauri` | Desktop shell |
| `fixtures` | Sample documents |

Apache-2.0. See [LICENSE](LICENSE). The bundled Noto fonts are under the SIL Open Font License;
see [their licence](crates/engine/fonts/LICENSE) and
[the emoji font's](crates/engine/fonts/NotoColorEmoji-LICENSE).
