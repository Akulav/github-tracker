# Changelog

All notable changes to Akulav Tracker are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Older versions are described on the
[releases page](https://github.com/Akulav/github-tracker/releases).

## [Unreleased]

## [2.3.0] - 2026-12-27

### Added

- **Command palette** (`Ctrl+K`, or the box at the top of the sidebar): type a few letters to jump to any repository, or to sync, switch pages, filter the list, check for updates or sign out.
- More keys: `J` / `K` and `Home` / `End` in the list, `C` copies the clone URL on a repository's page, `Ctrl+,` opens Settings, the mouse's Back button goes back.
- A status bar with the last sync, its progress, failing checks and what needs attention, and the most recent repositories in the sidebar.
- Text fields have a caret and a selection: arrows, `Home` / `End`, `Shift` to select, `Ctrl+A` / `C` / `X` / `V`.
- "Try again with the saved sign-in" when the app starts without a connection and without a cache.

### Changed

- **New look**: denser and quieter, with neutral light and dark themes, one-line rows, line icons, and page titles and actions in one top bar. The repository list has sortable column headers and filter tabs.
- `Ctrl+K` opens the command palette; `Ctrl+F` and `/` still filter the repository list.
- Numbers appear during a sync as each repository is read, instead of all at the end.
- What the pages show is computed once and kept until something changes, instead of on every redraw.
- The smallest window is 1024 points wide, so that the activity calendar is never cut off at its newest weeks.

### Fixed

- **Uninstalling with "delete data"** left `http-cache.json` (GitHub's answers, private repositories included) and `window.json` behind, and on Linux also the saved sign-in.
- An error that only mentioned "401" somewhere (in a repository's name, for example) signed you out and cleared the data.
- Signing out or clearing the cache during a sync let that sync write the old answers back.
- One repository that GitHub could not answer for left every repository without numbers; now it only affects the few asked for together with it, and that is reported.
- The REST and GraphQL limits were counted as one, and reaching the GraphQL limit gave an unclear message.
- The download of an update always showed 100 %, a failed download was called a failed check, and a check finishing during a download reset it.
- After opening a repository from a search, keys went on typing into the hidden search box; shortcuts did nothing while a field had the focus; keys reached fields behind an open dialog.
- Commits stuck on "Loading…" after an error or after clearing the cache, and not refreshed after a sync that brought a push.
- Sorting in descending order also reversed equal rows, the selection could run past the end of the list, and Back returned to the wrong scroll position.
- A repository listed twice when GitHub's pages shifted during a sync, a stack of notices without a limit, and odd wording ("1 repositories", "12 months ago" for a year).
- A window saved on a monitor that is gone opened out of sight.
- Error texts in a few places were shown without masking token-like text.

## [2.2.1] - 2026-12-27

### Changed

- Releases have one file per system. The second copies under the names from before 2.2.0 are gone: Akulav Tracker older than 2.2.0 can't update itself any more, download the current file once.

## [2.2.0] - 2026-12-22

### Changed

- Release files are named the same way in every Akulav project: `github-tracker-X.Y.Z-windows-x64-setup.exe`, `github-tracker-X.Y.Z-linux-x64` and `github-tracker-X.Y.Z-SHA256SUMS.txt`. The app looks for these names from now on. This release also carries the old names, so installed copies update to it as usual.

### Removed

- macOS builds: releases are for Windows and Linux only. Installed macOS copies keep working but get no more updates.

## [2.1.1] - 2026-12-21

### Added

- [docs/API.md](docs/API.md): the full API reference (every GitHub call, sign-in, caching, command line, update check).
- [docs/RELEASING.md](docs/RELEASING.md): versions, the changelog and how a tag becomes a release with checksums.

### Changed

- Releases follow the convention shared by every Akulav app ([docs/RELEASING.md](docs/RELEASING.md)): pushing a `vX.Y.Z` tag publishes the release (a push to `main` only runs the checks), and `SHA256SUMS.txt` now also lists the SHA-256 of the source archives. The workflows are `ci.yml` (checks and builds) and `release.yml`. The release file names are unchanged, so installed copies keep updating.

## [2.1.0] - 2026-12-03

### Changed
- **Lines of code over time, redrawn.** A real time axis (dates under it) that starts at zero, round gridlines with
  line counts, a soft gradient under the line, the latest size marked, and a tooltip with the size and date wherever
  you point. The card now fills its row instead of leaving a gap beside the Languages card.
- **Real numbers on a repository's page.** Lines of code now, at the peak, and the change over the last 30 days and
  12 months above the chart; commits in the last 12 months and 30 days, active days, streaks and the busiest day and
  week beside the activity calendar; lines added, removed and net under the code frequency; exact counts (1,564, not
  1.6k) in the tiles and the commit list.
- **Activity calendar** with month and weekday labels, and the weekly bars sitting over their own week's column. The
  Overview's contribution calendar shows the same numbers beside it, across all counted repositories.
- **Repository list in columns** under a header: language, the last 26 weeks, commits, lines, last commit (with its
  date) and stars (with open issues), the same width on every row.
- Language legends show each language's size next to its share.

### Fixed
- The chart covers the whole history: past 1,000 commits it is drawn from GitHub's weekly code frequency instead of
  stopping at the newest commits read.
- One huge week (a first commit, an import) no longer flattens the rest of the code frequency chart.

## [2.0.0] - 2026-11-29

### Fixed
- Builds on Linux: a newer `libc` dropped a constant that GPUI's archive code (`xattr` 0.2) still uses, so the lockfile pins `libc` 0.2.189 (and `mio` 1.2.0, which accepts it).

### Changed
- **A new window, drawn with GPUI** (Zed's GPU-accelerated UI) instead of egui. The system's own title bar with
  full-size Windows 11 minimise / maximise / close buttons and snap layouts. It follows your system's light or dark
  mode, with the look of Akulav's other apps (AutoNode, AkulavBox): their neutrals, 16 px cards, the blue → indigo
  gradient for primary buttons and a commit-green accent. The app's own icon in the sidebar and on the sign-in page.
- **Idle means idle**: the window sleeps until something happens (a sync result, a key, the mouse); a once-a-second
  tick only redraws when something shown changed. Measured: 0 ms of CPU in 10 s idle.
- **Far fewer API calls.** Commit counts, newest commits, languages and CI for 25 repositories come in one GraphQL
  query (they were two REST calls per repository), and every other request is conditional (ETag): unchanged data
  comes back as `304 Not Modified`, which doesn't count against your rate limit. The answers are kept on disk
  (`http-cache.json`, bounded, entries unused for 30 days dropped).
- **Rate limits are waited out, not hit**: a secondary limit's `Retry-After` is respected, a limit that resets within
  90 s is waited for, and requests slow down when fewer than 100 are left this hour.
- The repository list draws only the rows on screen (thousands of repositories scroll smoothly).
- On Linux the release is built on Ubuntu 22.04 (glibc 2.35+, X11 or Wayland); it was a glibc 2.28 cross build.

### Added
- **Failing CI alerts**: each repository's newest default-branch commit's checks (GitHub Actions and other CI) show
  as a badge in the list and on its page. A notice appears when a repository's checks turn red (Settings → *Tell me
  when CI fails*), a red line in the sidebar counts them, the overview lists them first, and a *Failing CI* filter
  shows just those.
- On a repository's page: *Issues* and *Actions* buttons, *Copy clone URL*, and `O` opens it on GitHub; every row in
  the list has an ↗ to open it on GitHub; commits open on GitHub with a click.
- *Clear cache* and a count of answers served from the cache in Settings; API calls left in the sidebar.
- `/` and `PgUp` / `PgDn` in the list (as the README said).

### Security
- Anything that looks like a GitHub token is masked (`[token]`) in every error message and notice, on top of the
  token never being written anywhere but the keychain. Repository names travel as GraphQL variables, never pasted
  into a query.

## [1.3.0] - 2026-11-21

### Changed
- **New look:** Windows 11's dark style, like Akulav's other apps: a flat #202020 window, #2b2b2b cards with hairline
  borders, the Windows accent blue for the interface (commits and added lines stay green, as on GitHub), 4 px
  controls and 8 px cards, Windows-style switches and navigation, and Segoe UI on Windows (Inter elsewhere). No
  more glows or gradients.

### Security
- The GitHub token is kept only in the system keychain, on Linux too (Secret Service: GNOME Keyring, KWallet).
  It is never written to a file any more; a plain `token` file left by an older version is deleted, so on Linux
  you sign in once more. Without a keychain the sign-in lasts for the session.

## [1.2.1] - 2026-11-20

### Changed
- Docs: a new `docs/ARCHITECTURE.md`, linked from the README.
- Code clean-ups so the build passes the newest Rust lints (no change in behaviour).

## [1.2.0] - 2026-11-12

### Changed
- **The system's own title bar and window buttons** (minimise, maximise, close, snapping, drag to move) instead of custom-drawn ones. The app's name and update status moved into the sidebar.
- **New look**, in the style of Akulav's Hyve and Lumen: a deep blue-black background with soft glows, the sidebar as a floating glass panel with the app name at the top, glass cards, the current page highlighted with a gradient, softer translucent buttons and a clear accent ring around the focused text field.

## [1.1.2] - 2026-11-12

### Changed
- New README in the same style as the other Akulav apps: download table, feature cards, per-OS getting started,
  where your data lives and the command line.

### Fixed
- Everything now stays in the folder you installed to: the window size and position are saved there (`window.ron`)
  instead of `%APPDATA%` / `~/.local/share`, and in-app updates download into the install folder (`update\`) instead
  of the system temp folder.
- A copy that is not installed keeps its data next to the program instead of in `%APPDATA%`.
- The uninstaller also removes the downloaded update and the saved window position.
