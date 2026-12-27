# Runbook

## Requirements

- Rust (stable)
- For the tray app: Windows with WebView2. It doesn't build on macOS or Linux, because `app/src-tauri/Cargo.toml` lists `anyhow` and `chrono` as Windows-only dependencies and `main.rs` uses `chrono` everywhere.
- For the installer: `cargo install tauri-cli --version "^2"`

`pfs-core` and `pfs-cli` are not tied to Windows.

## Test

```sh
cargo test -p pfs-core -p pfs-cli   # any platform
cargo test --workspace              # Windows
```

`crates/pfs-core/tests/real_filters.rs` runs on real NeverSink filters and **fails if it finds none**. It looks in `PFS_TEST_FILTER_DIR`, or the PoE2 filter folder if that isn't set. Outside a PC with the game set up, fetch some into a folder outside this repo:

```sh
git clone --depth 1 https://github.com/NeverSinkDev/NeverSink-Filter-for-PoE2 ../neversink
PFS_TEST_FILTER_DIR=../../../neversink cargo test -p pfs-core --test real_filters
```

Cargo runs a crate's tests from the crate's own folder, which is why that path goes up three levels. An absolute path is safer. In PowerShell, set it first: `$env:PFS_TEST_FILTER_DIR = "C:\path\to\neversink"`.

Cargo stops at the first test program that fails. To run the other tests on a machine without filters, add `--no-fail-fast`; the two real-filter tests will still be reported as failed.

## Try a sync without touching real files

Two folders matter: the data folder (`PFS_HOME`) and the filter folder (`filter_dir` in `config.toml`). Setting only the first still writes filters into the real PoE2 folder.

```powershell
$env:PFS_HOME = "$env:TEMP\pfs-dev"
cargo run -p pfs-cli -- config init
# In $env:PFS_HOME\config.toml, set:  filter_dir = 'C:\Temp\pfs-dev-filters'
cargo run -p pfs-cli -- config show    # check filter_dir before going on
cargo run -p pfs-cli -- diff
cargo run -p pfs-cli -- sync
```

Each run calls poe.ninja for real, so don't loop it.

The installed app allows one copy at a time. Quit it from the tray before starting a development build. A first run with a new `PFS_HOME` also turns on starting with Windows, so set `start_at_login = false` in that config first.

## Release

There is no CI. Releases so far are built by hand on Windows and published as `v<version>` with an NSIS installer.

1. Set the same version in `Cargo.toml` (`[workspace.package]`) and `app/src-tauri/tauri.conf.json`.
2. Run `cargo test --workspace`, which also updates `Cargo.lock`.
3. Commit as `Bump to <version>`.
4. Build: `cd app\src-tauri; cargo tauri build`.
5. Install it over the previous version and run one sync.
6. Create the GitHub release and attach the `..._x64-setup.exe`.

<!-- TODO(Peter): confirm steps 5 and 6, and add anything missing, such as signing or release notes. -->

## When something goes wrong

| Symptom | Look at |
|---|---|
| "no prices for <league>" | Normal early in a league. Nothing was written. |
| "generated filter failed validation" | The message names the check. See [rules/filters.md](rules/filters.md). |
| PoE2 refuses the filter | Usually an item name it doesn't know. Run `pfs rollback`, then find where the name came from. |
| Settings look reset in the app | `config.toml` doesn't parse. The app shows defaults while a sync reports the error. Fix the file before saving in the app, or the defaults replace it. |
| Items keep swapping tiers | Pin the item, or adjust thresholds or `hysteresis_margin`. |

Sync history is in `changelog.md` and `history.jsonl` in the data folder.
