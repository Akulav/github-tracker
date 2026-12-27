# Akulav Tracker: architecture

How the tracker is put together. What it does for users is in the [README](../README.md).

## Overview

One Rust program: a [GPUI](https://www.gpui.rs) window (Zed's GPU-drawn UI, the system's own title bar) on top of a
tokio backend. The window only draws; the backend talks to GitHub and reports back with events over a channel the
window awaits, so it sleeps until something happens (no polling, no frame loop).

```mermaid
flowchart LR
    UI[ui/<br/>pages and charts] -- jobs --> JOBS[backend/jobs.rs<br/>tokio]
    JOBS -- events --> UI
    JOBS --> GH[backend/github.rs<br/>REST + GraphQL]
    GH --> HC[backend/httpcache.rs<br/>ETags, http-cache.json]
    JOBS --> CACHE[backend/cache.rs<br/>cache.json]
    AUTH[backend/auth.rs<br/>device flow, gh CLI, token] --> GH
```

## Backend (`src/backend/`)

| File | Role |
|---|---|
| `auth.rs` | Signing in: the GitHub OAuth device flow (no password touches the app), a token from the GitHub CLI, or a personal access token. The token is kept only in the OS credential store (Windows Credential Manager, the Secret Service on Linux) |
| `github.rs` | GitHub's API: the user, their repositories (REST, paginated), a batched GraphQL summary per 25 repositories (commit count, newest commit, languages, CI state), weekly statistics (REST), the commit history (GraphQL); REST and GraphQL rate limits, each with its backoff; `redact()` masks token-like text |
| `httpcache.rs` | Conditional requests: each GET's ETag and body on disk; a `304 Not Modified` is answered from it (and costs no rate limit) |
| `jobs.rs` | Background work on the tokio runtime; every result goes to the UI as an `Event` |
| `cache.rs` | The last sync on disk (`cache.json`), so the app opens instantly and spares the rate limit |
| `stats.rs` | Derived numbers: freshness, totals across repositories, formatting |
| `net.rs` | A shared HTTP client, GETs with retries, streamed downloads |
| `settings.rs` | `settings.json` in the data folder |
| `demo.rs` | `--demo`: made-up repositories for trying the app without signing in |
| `update.rs` | Update check against the app's releases (one file per OS plus the checksums) |
| `install/` | Inno Setup on Windows (`installer/akulav-tracker.iss`); self-install on Linux |

The app only talks to `api.github.com` and `github.com` (sign-in, releases).

## Window (`src/ui/`)

| File | Role |
|---|---|
| `app.rs` | State, event handling, keyboard, the root view |
| `palette.rs` | The command palette (`Ctrl+K`): repositories and commands, fuzzy matching |
| `chrome.rs` | The sidebar, the status bar, toasts, the confirm and update dialogs, the install screen |
| `login.rs` | The sign-in screen (device flow, GitHub CLI token, personal access token) |
| `overview.rs` | Totals, activity over the year, languages, what needs attention |
| `repos.rs` | The searchable, filterable, sortable list (↑ / ↓ to move, Enter to open) |
| `detail.rs` | One repository: key numbers, code evolution, activity, languages, commits |
| `maintenance.rs` | The maintenance radar: how long since each repository's last commit |
| `settings_page.rs` | Account, updates, sync, install and about |
| `charts.rs` | Charts: contribution calendar, weekly bars, sparklines, stacked bars, code frequency (elements with tooltips) and the lines-of-code curve (painted path) |
| `derive.rs` | Per-repository numbers and the filtered list, computed once and kept until `App::touch()` (data or settings changed) or the next minute |
| `icons.rs` | The line icons (SVG, built into the program) and the asset source GPUI reads them from |
| `theme.rs`, `widgets.rs` | Neutral light and dark colours with a commit-green accent; the one-line text field (caret, selection, clipboard), buttons, bars, panels, tags, tooltips |

## Sync

1. On start the cached sync (`cache.json`) is shown at once.
2. A sync job lists the user's repositories (conditional: usually `304`), then asks one GraphQL query per 25
   repositories for their commit counts, newest commits, languages and CI state. A query that fails is halved until
   the repository that breaks it is alone with a few others, so one bad answer never hides the rest. Repositories that changed (a push,
   statistics a day old, checks still running) get their weekly statistics (REST, conditional). GitHub computes some
   statistics lazily (it answers `202 Accepted` first); those are asked again shortly after.
   A `Retry-After` is waited out, a limit resetting within 90 s too; with fewer than 100 calls left it slows down.
3. Each repository reaches the UI as an event as soon as it is read, and the finished sync replaces the cache.

## Releases

A release carries the setup for Windows, a self-installing program for Linux x64 and the checksums
([RELEASING.md](RELEASING.md) has the names). The same file installs and updates.
