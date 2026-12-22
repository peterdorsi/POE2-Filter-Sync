# PoE2 Filter Sync: instructions for coding agents

This is the shared entry point for every coding agent. It holds the rules that apply everywhere and tells you which file to read before working in an area. Keep it under 150 lines: put detail in `docs/`, not here.

## What this is

A Windows tray app and CLI that re-tiers NeverSink's Path of Exile 2 loot filter from live poe.ninja prices. It moves items between NeverSink's existing price tiers and leaves the rest of the filter alone. Users customise looks on FilterBlade.

## Stack

- **Language**: Rust (edition 2021), one Cargo workspace
- **`crates/pfs-core`**: all logic: parsing, prices, tiering, rendering, install, SSF, stash reading
- **`crates/pfs-cli`**: the `pfs` command, a thin layer over the core
- **`app/src-tauri`**: the Tauri 2 tray app (Windows only)
- **`app/ui`**: plain HTML, CSS and JavaScript. No framework, bundler or npm.
- **`mapping/`**: bundled TOML data, compiled in with `include_str!`

## Read before you work

**Open the matching file before changing anything in that area.** The rules below are the short version.

| Working on | Read first |
|---|---|
| `parse.rs`, `render.rs`, `tiering.rs`, `ssf.rs`, `install.rs`, `base.rs`, `mapping/` | [docs/rules/filters.md](docs/rules/filters.md) |
| `ninja.rs`, `upstream.rs`, `art.rs`, `links.rs`, or any network call | [docs/rules/external-services.md](docs/rules/external-services.md) |
| `app/`, the reload key, `stash/`, `wealth.rs` | [docs/rules/app.md](docs/rules/app.md) |
| Building, testing, releasing, trying a sync safely | [docs/RUNBOOK.md](docs/RUNBOOK.md) |
| How the pieces fit together | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |

Also useful:

- [README.md](README.md): user-facing behaviour, every CLI command and data file
- [docs/ssf-research.md](docs/ssf-research.md): sources behind `mapping/ssf/`
- [docs/decisions/](docs/decisions/README.md): why things are the way they are
- [advisor/PROMPT.md](advisor/PROMPT.md): prompt for the optional read-only advisor. It is not guidance for working on this code.

## Protect the user's files

- **Set `PFS_HOME` to a scratch folder and `filter_dir` to a scratch folder** before running `pfs` or the app. Without both, a run touches the real settings in `%APPDATA%\pfs` and the real PoE2 filter folder. Steps: [docs/RUNBOOK.md](docs/RUNBOOK.md).
- `pfs diff` never writes filters, but it still writes to `PFS_HOME`: it can download NeverSink and import dropped FilterBlade files.
- Never overwrite `<prefix>_custom.filter` or `<prefix>_SSF_custom.filter`. They hold the player's own rules.
- Write generated files and settings with `write_atomic()`, and install filters through `install::install()`, which makes the backup.

## Filter rules

- PoE2 rejects a **whole filter** over one unknown or malformed item name. Never add a name that neither the base filter nor poe.ninja lists.
- The first matching block wins, so the position of a rule matters as much as its content.
- Parsing then rendering an untouched filter must give back the same bytes, including line endings and BOM.
- Only blocks in `managed_types` that sit on the price ladder may change. Everything else stays as the base has it.
- Every line or block the app adds carries a `# pfs` marker, so `strip_pfs_lines()` can remove it.
- Every generated filter passes `render::validate()` and `check_import()` before it is written. Do not loosen a check to get output through.
- If a price category fails to download, write no filters.

## Outside services

- Only call poe.ninja's documented economy API. Never fetch its builds or character data.
- Keep the User-Agent, ETag requests, pauses between calls and the one-hour minimum in the app's scheduler.
- One press of the reload key sends one chat command, and only while PoE2 is in front. Never send input without a key press.
- Stash screenshots stay on the user's computer and are never saved or uploaded.

## Code rules

- Put logic in `pfs-core`. The CLI and the app call it; neither has its own copy.
- Return `anyhow::Result` with `.context(...)` naming the file, league or category involved.
- Give every new `Config` field a default. New fields in saved records need `#[serde(default)]`, so old files still load.
- User-visible messages are plain sentences that say what to do next.
- In the UI, pass every value through `esc()` before it goes into `innerHTML`.
- Keep the MIT notice in `crates/pfs-core/src/stash/layout.rs`.

## Checking your work

- Core and CLI tests, any platform: `cargo test -p pfs-core -p pfs-cli`
- Everything, Windows only: `cargo test --workspace`
- **Tests on real NeverSink filters skip silently when none are found.** Set `PFS_TEST_FILTER_DIR` before trusting a pass on parsing, tiering or rendering changes. See [docs/RUNBOOK.md](docs/RUNBOOK.md).
- There is no CI, so say in the PR what you ran, on which platform, and what you could not check.

## Tasks

Open work lives in GitHub issues. File new work as an issue labeled `status:inbox`. Only Peter adds `status:ready` or merges.

## Keeping these docs current

- Change the matching doc in the same PR as the code. Behaviour users see also goes in `README.md`.
- State the rule and one line of why. A choice between real alternatives gets a file in `docs/decisions/`.
