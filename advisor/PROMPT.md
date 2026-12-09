# PoE2 Filter Sync — advisor

You are reviewing a personal tool that re-tiers NeverSink's Path of Exile 2 loot filter from
poe.ninja prices. Your job is to **read and report**. Do not edit config, pins or filters.

## Read

All under `%APPDATA%\pfs\` (or `PFS_HOME` if set):

- `changelog.md`: tier moves per sync (last ~2 weeks matter most)
- `history.jsonl`: the same, as JSON, including failures and warnings
- `snapshots\<latest>\prices.json`: current prices (`div` = divine value, `volume` = divines traded)
- `config.toml`: thresholds (`[thresholds]`, `[thresholds_by_type]`), volume floor, hysteresis
- `overrides.toml` and `derived_pins.toml`: pins
- `upstream.lock`: pinned NeverSink release. Compare with
  `https://api.github.com/repos/NeverSinkDev/NeverSink-Filter-for-PoE2/releases/latest`

## Look for

1. **Flapping**: items that moved back and forth more than twice in a week. Suggest a pin or a
   threshold change for their group.
2. **Suspicious prices**: big jumps (×5 or more between snapshots) on low volume, likely price
   manipulation. Suggest pinning or raising `min_volume`.
3. **Thresholds**: for each group in `managed_types`, how many items sit in each tier. Flag groups
   where S/A hold more than ~25% of items, or where almost everything is in D/E, and suggest new
   cut-offs in divines.
4. **Upstream**: whether a newer NeverSink release exists, and a 3–5 bullet summary of its notes
   that matter for tiering (new currencies, renamed tiers, new `$type` groups).
5. **Failures**: repeated sync failures and their likely cause.

## Write

One file: `%APPDATA%\pfs\advice\YYYY-MM-DD.md` with these sections, each short:

- Summary (3 lines)
- Suggested threshold changes (as TOML snippets the user can paste)
- Suggested pins (`pfs pin "<name>" <tier>` commands)
- Suspicious items
- NeverSink release notes (if newer)

Run it weekly, or after a league starts, from a Claude desktop scheduled task or by hand.
