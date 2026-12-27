# App rules

Read before changing the tray app, its UI, the reload key or stash reading. The short version is in [AGENTS.md](../../AGENTS.md).

## Tauri commands

- A command is a thin wrapper over `pfs-core` that returns `Result<_, String>`, with errors formatted by `err()`.
- Register a new command in `generate_handler!` in `main()`.
- The window has only `core:default` permission. File, browser and dialog access goes through Rust commands with fixed targets, never a path or URL from the UI.
- Read settings with `load_config()` in anything that writes files, and save with `Config::save()`. `config()` falls back to defaults, so it is for display and timing only.
- Only one sync runs at a time, guarded by `AppState::syncing`. Call `run_sync()`, not `pfs_core::sync()`.
- Don't hold a `status` lock across an `.await`.
- Closing the window hides it. The app quits from the tray menu.

## UI

- Plain JavaScript, no build step. The content security policy allows only the app's own scripts, so nothing can load from a CDN.
- Item names and messages come from outside. Use `textContent`, or `esc()` inside `innerHTML`.
- Prices are stored in divines and converted for display. Past syncs use the rates saved with them.
- Use the colour variables at the top of `style.css`.

## Reload key

- One press sends one `/reloaditemfilter`, which is what keeps it within GGG's macro rules. Never add timers, repeats or automatic sends, including after a sync.
- The key is registered only while the PoE2 window is in front, so it stays free for other programs. PoE1 uses the same window class; the title tells them apart.
- `send()` checks the window again before typing and puts the clipboard text back afterwards.

## Stash reading and wealth

- Everything runs on the user's computer. Never save, log or upload a screenshot. Only pictures of slots the user corrected are kept.
- A wrong answer is worse than none. Leave a doubtful name empty and mark a doubtful count for checking.
- The match thresholds in `stash/mod.rs` were set from real screenshots. Changing one needs new evidence, noted in the PR.
- `pfs wealth --save` refuses to save uncertain readings. Keep it that way.
- `stash/layout.rs` is adapted from PoE Wealth (MIT). Keep its licence notice.
