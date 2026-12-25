@AGENTS.md

## This fork (pdfcraft-xadrez)

`DarcioAlberico/pdfcraft-xadrez` is a modified version of PdfCraft for chess books. What it adds to `AGENTS.md`:

- **It has no CI.** `cargo xtask chess-gate --models DIR --engine EXE` (or `--no-models`) runs the format check, the scans, clippy, the tests, `xtask layers`, `xtask assets` and the wasm checks for what changed since `origin/main`, stage by stage, and fails on any test failure that `xtask/known-failures.toml` does not list (plan A9-Q1a). Since A9-Q1b it also runs the benches against `main`'s baselines when the walker or the vision changed, the `perf_` tests in release, and with `--full` the 38 books and the fuzz; `cargo xtask chess-gate --baseline` makes the baselines (`C:/Python-Chess2/cargo-targets/gate`).
- **Scope builds and tests to the crates you touched**, with `-j 2` and a `timeout`: a full `--workspace` build has locked up the development machine. Parallel agents use a separate `CARGO_TARGET_DIR` and git worktree each.
- **Translations are a build input.** Set `CRAFT_I18N_DIR` to a [craft-i18n](https://github.com/storytold/craft-i18n) checkout at the commit in `craft-i18n.rev`; without it the build's own interface is English only, but for the chess, eraser and knife texts in `crates/ui-egui/src/i18n/*.tsv`.
- **`main` is never pushed to directly.** Branch from an up-to-date `main` as `<type>/<slug>` and open a PR into `main`; upstream (`storytold/pdfcraft`) comes in by merge.
- **No ArtCraft logos.** `docs/brand/LICENSE-brand.txt` requires a modified version to remove them, so upstream's `docs/brand/` images, and code or pages that show them, stay out when upstream is merged.
- **`vendor/hayro-interpret` is ours**: the craft-libs copy plus `Glyph::char_code` and `Glyph::base_font`, which chess figurine fonts are read by. `vendor/README.md` says how to refresh it when craft-libs' `rev` moves.
