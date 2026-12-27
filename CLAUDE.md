# CLAUDE.md

Notes for working on **Akulav Tracker** (repo `github-tracker`, crate `akulav-tracker`), made by Akulav: every GitHub
repository the user owns at a glance, and which ones need attention. Rust + GPUI (Zed's UI). It only talks to GitHub.
One file per OS that installs and updates itself (same model as `akulav-mc-launcher`).

## Commands

```bash
cargo run
cargo test                                   # CI runs: cargo test --release
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## Layout

- `src/backend/` — `github.rs` (API client), `auth.rs` (token sign-in, stored in the OS keyring via `keyring`),
  `cache.rs`, `stats.rs`, `jobs.rs` (background work), `demo.rs` (offline sample data), `settings.rs`, `net.rs`,
  `update.rs` (GitHub releases + checksums), `install/`
- `src/ui/` — GPUI app (`app.rs`: state, events, keys, root view; `chrome.rs`: sidebar, status bar, toasts, dialogs,
  install; `palette.rs`: the Ctrl+K command palette; `icons.rs`: SVG line icons),
  pages (`overview.rs`, `repos.rs`, `detail.rs`, `maintenance.rs`, `login.rs`, `settings_page.rs`), `charts.rs`,
  `derive.rs` (cached; call `App::touch()` when data or settings change), `theme.rs` (light + dark tokens), `widgets.rs` (text field, buttons, cards, tooltips)
- `src/backend/httpcache.rs` — ETags + bodies on disk; every API GET is conditional
- `installer/akulav-tracker.iss` — Inno Setup script. **Never change its AppId.**

## Rules

- The GitHub token lives only in the OS keyring. Never write it to settings, cache, logs or error messages.
- Use the demo data for screenshots and UI checks; never commit real account data or tokens (test strings like the
  one in `auth.rs` tests must stay obviously fake).
- Never block the UI thread on network calls; they go through `jobs.rs` (events arrive on a futures channel the
  window awaits: never add a polling timer). Respect GitHub rate limits: GETs go through `Api::get` (ETag, backoff),
  per-repository fields through the batched `Api::summaries` GraphQL query (names as variables, never in the query).
- Anything shown or logged from an error goes through `github::redact` (token-shaped text masked).
- `AKULAV_START_PAGE=repos|repo|maintenance|settings` with `--demo` opens a page directly (screenshots);
  `AKULAV_START_PALETTE=1` opens the palette, `AKULAV_THEME=light|dark` overrides the system theme.
- GPUI layout: cut text with `.one_line()` (not `.truncate()`), and give it `flex_1` or `flex_none` + `max_w`. In
  stretched panels percentage widths resolve to nothing: use flex weights.
- Release asset names are read by installed copies' updater: keep them. Version in `Cargo.toml`, changes in
  `CHANGELOG.md`; `Cargo.lock` is committed.

## Releases

The convention shared by every Akulav app, in [docs/RELEASING.md](docs/RELEASING.md): SemVer, one version file,
`CHANGELOG.md` with `## [X.Y.Z] - YYYY-MM-DD` sections, a release commit `vX.Y.Z: <summary>` tagged `vX.Y.Z`.
Pushing the tag runs `.github/workflows/release.yml`: `ci.yml` again (its build jobs leave the release files as
artifacts), then a release with `github-tracker-X.Y.Z-windows-x64-setup.exe`, `github-tracker-X.Y.Z-linux-x64` and
`github-tracker-X.Y.Z-SHA256SUMS.txt` (also covering the source archives).
A push to `main` only runs `ci.yml`. `bash .github/scripts/version.sh` (the same in every repository) checks the
version file against the changelog; with a tag it prints that version's notes.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships. It is local only (`graphify-out/` is git-ignored).

Rules:
- When graphify-out/graph.json exists, run `graphify query "<question>"` before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. Read raw files only for lines the graph or an earlier read already located. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost). If graphify-out/ is missing, rebuild it the same way.
