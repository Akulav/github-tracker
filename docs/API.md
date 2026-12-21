# API reference

Akulav Tracker is a desktop program: it has no server of its own. Its interfaces are the **GitHub APIs it reads**
(it never writes to GitHub), **signing in**, the **start-up flags and environment variables**, the **files** it keeps,
and the **update check** against this repository's releases. This page documents each: what it does, how and why.
The code is in `src/backend/` (`github.rs`, `auth.rs`, `httpcache.rs`, `cache.rs`, `settings.rs`, `update.rs`,
`install/`).

| Interface | Where |
|---|---|
| [GitHub REST and GraphQL](#github-api-what-it-reads) | `src/backend/github.rs` |
| [Signing in](#signing-in) | `src/backend/auth.rs` |
| [Caching and rate limits](#caching-and-rate-limits) | `src/backend/httpcache.rs`, `cache.rs`, `github.rs` |
| [Start-up flags](#start-up-flags) and [environment variables](#environment-variables) | `src/main.rs`, `src/backend/install/` |
| [Files](#files) | `src/backend/install/mod.rs`, `settings.rs` |
| [Update check](#update-check) and [release files](#release-files) | `src/backend/update.rs`, `.github/workflows/release.yml` |

---

## GitHub API: what it reads

Every request goes to `https://api.github.com` with the user's token as a bearer token. The app only **reads**: the
only POST requests are GraphQL queries and the two sign-in calls below.

| Request | What for | How |
|---|---|---|
| `GET /user` | The signed-in account (login, name, avatar, profile link, public repos, followers) | Once per sync |
| `GET /user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member` | Every repository the account can see | Follows the `Link: rel="next"` header page by page, stops after 5000 repositories |
| `POST /graphql`: summaries | Commit count, newest commit (hash, headline, date, author, link), languages and CI state (`statusCheckRollup`) of the default branch | One query for **25 repositories at once** (`BATCH`), each aliased `r0`…`r24`, instead of two REST calls per repository |
| `POST /graphql`: history | The default branch's commits with additions and deletions, newest first, for the charts and lines of code | 100 per page, up to 1000 commits (`HISTORY_MAX`). When GitHub times out on big diffs the page size halves (down to 10) and the page is retried |
| `GET /repos/{owner}/{repo}/stats/commit_activity` | Commits per week for the last year | REST only (not in GraphQL); asked for both statistics at once |
| `GET /repos/{owner}/{repo}/stats/code_frequency` | Lines added and deleted per week | Same |

GitHub's statistics answers mean different things, and the app keeps them apart (`Fetched`): `200` the data,
`202` "still computing" (the previous numbers stay and the repository is marked pending), `204`/`409` an empty
repository, `422` not computed for very large repositories, `404` gone or no access.

Why GraphQL for summaries and history: a sync of a hundred repositories would otherwise cost hundreds of REST calls
against the 5000-an-hour limit; batched queries keep a full sync to a handful.

## Signing in

Three ways in, all ending with a token kept **only in the operating system's credential store** (Windows Credential
Manager, macOS Keychain, the Secret Service on Linux) under the app's id and `github-token`. The token is never
logged, never written to settings, the cache or an error message (`redact()` removes token-shaped text from errors).
An older plain `token` file from early versions is deleted on first use.

| Way | How |
|---|---|
| **Sign in with GitHub** (device flow) | `POST https://github.com/login/device/code` with the client id and scopes `repo read:user read:org`; the app shows the code and opens github.com/login/device; it polls `POST https://github.com/login/oauth/access_token` until approved or cancelled. No password ever reaches the app. Needs the client id of an OAuth App with device flow enabled, built in from `AKULAV_GITHUB_CLIENT_ID` (repository variable `OAUTH_CLIENT_ID` in CI) or set at run time |
| **GitHub CLI** | When `gh` is installed and signed in, the token `gh auth token` prints is offered as a one-click sign-in |
| **Personal access token** | Pasted by the user (the app links to github.com/settings/tokens/new with `repo`); checked for a token-like shape first |

Why `repo`: private repositories' statistics need it. `read:org` lets organization repositories appear.

## Caching and rate limits

- **Conditional requests** (`http-cache.json`): the `ETag` and body of every `api.github.com` GET are kept. The next
  request sends `If-None-Match`; GitHub answers `304 Not Modified` when nothing changed, and a 304 doesn't count
  against the rate limit, so syncing unchanged repositories is almost free. Only response bodies are stored, never
  the token or request headers; entries unused for 30 days are dropped and the file is bounded.
- **Last sync** (`cache.json`): the whole result of the last sync, so the app opens instantly with the old numbers and
  then refreshes. It carries a format number; an older format is ignored rather than misread.
- **Rate limits**: `x-ratelimit-remaining`, `-limit` and `-reset` are read from every answer. Under 100 requests
  left, requests are spaced 400 ms apart. A `403`/`429` with `Retry-After`, or with the limit at 0, waits until the
  reset if that is at most 90 s, at most twice, and otherwise stops with a message saying when the limit resets. A bare
  `429` waits a minute.

## Start-up flags

| Flag | Effect |
|---|---|
| `--version` | Prints the version and exits |
| `--demo` | Made-up account and repositories, no network (same as `AKULAV_DEMO=1`): for screenshots and trying the app |
| `--installed` | Set by the setup or self-installer after a fresh install |
| `--updated-from <version>` | Set by the updater after replacing the program: the app says what changed |
| `--uninstall` | Linux and macOS: asks, then removes the install folder and its menu entries |
| `--portable` | Runs from where it is and keeps its files next to it (same as `AKULAV_PORTABLE`, or a `portable.txt` next to the program) |
| `--here` | Don't offer to install this once |

## Environment variables

| Variable | Effect |
|---|---|
| `AKULAV_DATA_DIR` | Use this folder for all data (tests, a second profile) |
| `AKULAV_PORTABLE` | Same as `--portable` |
| `AKULAV_DEMO` | Same as `--demo` |
| `AKULAV_GITHUB_CLIENT_ID` | OAuth App client id for "Sign in with GitHub" (build time or run time) |
| `AKULAV_UPDATE_URL` | Read the "latest release" JSON from this URL instead of GitHub (testing the updater) |
| `AKULAV_START_PAGE` | Open on `repos`, `maintenance`, `settings` or `repo` (screenshots) |

## Files

Everything lives in **one folder**: the install folder when installed, else next to the program (`data_root()`).
Nothing goes to `%APPDATA%` or `~/.local/share`; the token is the one thing elsewhere, in the credential store.

| File | Contents |
|---|---|
| `settings.json` | `auto_check_updates`, `include_forks`, `include_archived`, `only_owned`, `sync_on_start`, `sort`, `sort_desc`, `ci_alerts`; missing keys take defaults |
| `cache.json` | The last sync (account, repositories, summaries, statistics, history) |
| `http-cache.json` | ETags and bodies for conditional requests |
| `avatars/` | Downloaded avatars |
| `window.json` (`window.ron` on older versions) | Window size and position |
| `update/` | A downloaded update until it is installed |

## Update check

When `auto_check_updates` is on: `GET https://api.github.com/repos/Akulav/github-tracker/releases/latest` (or
`AKULAV_UPDATE_URL`), drafts and pre-releases ignored, the tag's `v` dropped and the version compared numerically. An
update is offered only when the release has this system's file **and** a line for it in `SHA256SUMS.txt`. The
download's SHA-256 must match that line before it is applied: on Windows the setup runs with `/UPDATE` into the same
folder, on Linux the binary in the install folder is swapped, on macOS the binary inside the `.app` bundle; then the
app restarts with `--updated-from`. No identifier is sent; it is the same request a browser makes.

## Release files

Their names are API: installed copies download them by name. They never change.

| File | System |
|---|---|
| `AkulavTracker-setup.exe` | Windows 10/11 x64: Inno Setup, installs and updates the same folder |
| `AkulavTracker-linux-x64` | Linux x64 (glibc 2.35+): the program, installs itself into a folder you pick |
| `AkulavTracker-macos-arm64` | macOS Apple Silicon: the program, installs itself as an `.app` into a folder you pick |
| `SHA256SUMS.txt` | SHA-256 of the three and of the source archives (`github-tracker-X.Y.Z.zip`, `.tar.gz`) |

How releases are made: [RELEASING.md](RELEASING.md).
