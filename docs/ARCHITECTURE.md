# Architecture

How the code works today. User-facing behaviour is in the [README](../README.md).

## Sync, step by step

`sync()` in `crates/pfs-core/src/sync.rs` is the one pipeline. The app and the CLI both call it.

1. Load `config.toml`, the category mapping, pins and the last tier state.
2. `upstream::ensure()` loads the pinned NeverSink release. With none pinned, it downloads the latest, or falls back to NeverSink files already in the filter folder.
3. `base::check_dropped()` imports new FilterBlade exports from `bases\filterblade\`. In a dry run it only warns that they are waiting.
4. `ninja::fetch_prices()` fetches every category. Any failure stops the sync.
5. `tiering::assign()` decides one tier per item. It uses the lowest strictness level as its reference, so all levels agree.
6. For each strictness level: `render::apply()` builds the filter from its base, then `render::validate()` and `check_import()` check it.
7. If enabled, `build_ssf()` builds the SSF filter. A failure here becomes a warning and never blocks the priced filters.
8. `install::install()` backs up the current files, then replaces them.
9. State, history and changelog are saved.

With `dry_run`, step 3 imports nothing, and steps 8, 9 and the price snapshot are skipped. A dry run can still write to the data folder:

- the data folder itself, if it doesn't exist
- `upstream\` and `upstream.lock` (step 2), only when no release is pinned or its files are missing
- `cache\ninja\` (step 4)
- `cache\art\`, written by the app when it draws the preview table

## Core modules (`crates/pfs-core/src/`)

| Module | Job |
|---|---|
| `sync` | The pipeline above |
| `config` | Data paths, settings, pins, category and stack-limit mapping, atomic writes |
| `parse` | Lossless filter parser (`FilterDoc`, `Block`, `Tag`) and the `# pfs` markers |
| `tiering` | Price to tier: thresholds, hysteresis, step cap, floors, pins |
| `render` | Applies tiers to a base, adds stack rules and the import line, validates |
| `ninja` | poe.ninja client, league choice, price snapshots |
| `upstream` | NeverSink releases: download, pin, compare |
| `base` | FilterBlade imports and the pins derived from them |
| `install` | File names, atomic install, backups, rollback, custom rules files |
| `ssf` | The optional SSF filter: core layer plus a build layer |
| `history`, `summary` | Sync log, changelog and the plain-language summary |
| `stash`, `wealth`, `art` | Screenshot reading, saved stash values, item art |
| `links` | PoE2DB addresses |

## Terms

- **Base**: the filter a level starts from: a FilterBlade import if there is one, otherwise the pinned NeverSink file.
- **Group** (`ty`): NeverSink's `$type->`, such as `currency->omen`.
- **Ladder**: the price tiers `s a b c d e`. Uniques use `t1 t2 t3 hideable` for S, A, B and C.
- **Managed type**: a group listed in `managed_types` in `mapping/categories.toml`.
- **Group prices**: prices for one group only. Uniques are priced by base type, so their names can't share the general price list.
- **Adopt**: add an item poe.ninja lists but the filter doesn't know.

## Tray app (`app/`)

- `src-tauri/src/main.rs`: tray, scheduler and the Tauri commands the UI calls.
- `src-tauri/src/reload.rs`: the reload key.
- `ui/app.js`: renders everything from `get_state` and calls commands with `invoke`.
- The scheduler waits at least an hour between syncs, or 30 minutes after a failed one.

## Data

Everything is in `%APPDATA%\pfs\`, or `PFS_HOME` if set. The README lists each file. `state.json`, which it leaves out, holds the current tier of each item and any pending move.

`mapping/` files are compiled into the program. A copy in the data folder replaces the bundled one completely; the two are not merged.
