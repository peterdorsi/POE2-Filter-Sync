# PoE2 Filter Sync

A small Windows tray app (Rust + Tauri) that keeps **NeverSink's Path of Exile 2 loot filter**
tiered by live **poe.ninja** prices, every few hours, without FilterBlade's paid auto-updater.
You keep customising colours, sounds and rules on FilterBlade. This app only moves items between
NeverSink's price tiers.

![PoE2 Filter Sync: the Overview tab after a sync, listing tier changes with item art, groups and poe.ninja prices](docs/screenshot.png)

> Not affiliated with or endorsed by Grinding Gear Games, NeverSink, FilterBlade or poe.ninja.

## How it works

```
NeverSink release (GitHub)  ─┐
  or your FilterBlade export ├─► base filter (looks + rules)
                             │
poe.ninja PoE2 prices ──────►├─► tiering (thresholds, hysteresis, pins, safeguards)
                             │
                             └─► PFS_<n>_<Strictness>.filter in your PoE2 filter folder
```

- Only the **price tiers** of these NeverSink groups are touched: currency, catalysts,
  delirium emotions, essences, omens, fragments, lineage gems, socketables (runes, soul cores,
  idols), league crafting (Verisium alloys and Forgemarks) and uniques. Everything else is
  byte-for-byte from the base.
- **Uniques** are tiered by base type, as NeverSink does: each base gets the price of its most
  valuable unique that isn't corrupted and has at least 5 listings. Unique tiers `t1`, `t2`, `t3`
  and `hideable` count as S, A, B and C; the default lines are 5, 1 and 0.1 div. Special unique
  tiers (boss drops, multi-unique bases, corrupted) are never touched.
- New items that poe.ninja lists but the filter doesn't know yet are added to their group.
  A Runemastered or Runeforged base is added only if its plain version is known too, because one
  outdated name makes PoE2 reject the whole filter. The sync shows a warning for names left out.
- **Stacks:** a stack worth tier S or A gets that tier's style. This covers the items NeverSink
  ranks by stack size (splinters and Verisium); other currency drops one at a time. For each,
  PFS adds a `StackSize >= N` rule (N = 3, 5, 10 or 20) ahead of NeverSink's own rules for the
  item, e.g. 10 splinters worth 0.5 div look like an S-tier fragment. Lower tiers are left to
  NeverSink's own stack rules, which rank big stacks by size. Sizes above the item's stack limit
  are skipped. The limits are a fixed list in `mapping/stack_limits.toml`, taken once from the game
  data. Which groups count, and whose looks they borrow, is `stack_styles` in
  `mapping/categories.toml`. Turn it off in Settings (`stack_tiers`), or change the sizes with
  `stack_sizes` in `config.toml`.
- **Safeguards:**
  - an item must clear a tier line by 15%, or stay past it for 2 syncs, before it moves;
  - at most 2 tiers per sync, and at most 1 tier below NeverSink's own placement;
  - an item NeverSink rates S or A never drops below C;
  - for 48 h after a league change, items only move up;
  - if a price category fails to download, nothing is written.
- **Your own rules:** every price-tiered filter imports `PFS_custom.filter` from the filter folder
  ahead of all its other rules (`Import "PFS_custom.filter" Optional`), so rules you put there
  win over NeverSink's and the price tiers, and survive every sync. PFS creates it with a few
  commented examples and never changes it afterwards; Settings → Open my rules opens it.
  Turn it off in Settings (`custom_rules`).
- Item names in the app link to the item's page on [PoE2DB](https://poe2db.tw/us/).
- Prices can be shown in divine, exalted or chaos orbs, using poe.ninja's rates. Past syncs keep the rates from their own day.
- Output goes to new files (`PFS_*`), so your original filters stay as they are. The last 20
  builds are kept as backups for rollback.
- PoE2 doesn't reload filters on its own. After a sync, type `/reloaditemfilter` in chat, or press
  the app's reload key (F9 by default, set in Settings). The key only works while PoE2 is the
  window in front, and one press sends that one command.

## Install / run

Requires Rust (stable) and WebView2, which ships with Windows 11.

```powershell
cargo build --release
.\target\release\poe2-filter-sync.exe
```

On first run the settings window opens and the app registers itself to start with Windows (in
the tray). To build an installer instead:

```powershell
cargo install tauri-cli --version "^2"
cd app\src-tauri; cargo tauri build
```

### CLI

The same engine as a command-line tool (`target\release\pfs.exe`):

| Command | What it does |
|---|---|
| `pfs diff` | Show the tier moves a sync would make. Leaves filters, bases and pins alone ([what it may write](#previews)). |
| `pfs sync` | Fetch prices, re-tier and install the filters. |
| `pfs rollback [n]` | Restore the filters from before the last sync (or the nth backup). |
| `pfs status` | Show recent syncs, the upstream release and bases. |
| `pfs leagues` | List the poe.ninja PoE2 leagues. |
| `pfs pin "Orb of Chance" a` | Pin an item to a tier. `pfs unpin "Orb of Chance"` removes it. |
| `pfs base import <file> [--pins]` | Use a FilterBlade export as the base for its strictness. |
| `pfs base list` | Show which base each strictness uses. |
| `pfs base reset <n>` | Go back to the plain NeverSink base for strictness `n`. |
| `pfs upstream update` | Download a NeverSink release (latest by default). |
| `pfs upstream status` | Show the pinned release and whether a newer one exists. |
| `pfs upstream seed` | Use NeverSink filters already in your filter folder (works offline). |
| `pfs wealth <image> [--save]` | Read a Currency tab screenshot and show what it is worth. |
| `pfs ssf on [--build <id>]` | Also write the SSF filter on every sync. `pfs ssf off` stops it. |
| `pfs ssf builds` | List build profiles. |
| `pfs ssf show` | Print the rules the SSF filter adds. Writes nothing. |
| `pfs config init` | Write a `config.toml` with all defaults. |

### Previews

`pfs diff`, `pfs sync --dry-run` and the app's **Preview changes** don't write filters or your
rules files, import FilterBlade files, or change bases, pins, tier state, history or price
snapshots. They may still write these to the data folder (`%APPDATA%\pfs`):

- A NeverSink release, when none is pinned or the pinned files are missing, since a preview
  needs a base.
- The poe.ninja response cache (`cache\ninja\`).
- In the app, item pictures for the preview table (`cache\art\`).

If a new FilterBlade export is waiting in `bases\filterblade\`, the preview says so and doesn't
include it.

## Customising with FilterBlade

1. On FilterBlade (game: PoE2), change colours, sounds, beams and show/hide rules.
2. Download the filter.
3. In the app: **Bases → Import FilterBlade…** (or `pfs base import <file>`). You can also drop
   the file in `%APPDATA%\pfs\bases\filterblade\`, and the next sync picks it up. A preview doesn't.

The import reads the strictness and NeverSink version from the file header. It compares tier
membership against that exact NeverSink release, or the nearest older one if FilterBlade's
version has no GitHub release.

- **Tier differences are reported, not pinned, by default.** FilterBlade exports often carry
  FilterBlade's own economy tiering, so most differences aren't your choices.
- Tick **Keep tier differences as pins** (`--pins`) only when the moves are yours.
- When NeverSink publishes a new release, update the upstream and re-export from FilterBlade.
  FilterBlade carries your changes forward.

## SSF filter

An optional extra filter for solo self-found characters, `PFS_SSF.filter`. Turn it on in Settings
or with `pfs ssf on`. It starts from one of your bases (Semi-Strict by default) at NeverSink's own
tiers, with no prices, and adds:

- **Core rules** (`mapping/ssf/core.toml`): chance bases for uniques SSF players use, bases for
  leveling uniques (only below area level 65), currency shards, Magic boots later in the campaign
  and Ultimate Flasks in early maps.
- **A build profile** (`mapping/ssf/builds/*.toml`): the bases, jewellery and runes one build
  wants, and the best weapon and armour bases for each area level while you level. It can also fade
  (never hide) rares the build can't use during the campaign. `titan-slam` is included.

NeverSink's styles for exceptional items and high-tier unidentified items still come first.

Your own SSF rules go in `PFS_SSF_custom.filter`; `PFS_custom.filter` doesn't apply here. To change
the lists, put your own `core.toml` or `builds\<id>.toml` in `%APPDATA%\pfs\ssf\`. Names that
neither the base filter nor poe.ninja lists are left out with a warning, because PoE2 rejects a
filter with an unknown item name. Sources: `docs/ssf-research.md`.

## Wealth

The Wealth page values your Currency stash tab from a screenshot. Take one of the Stash window or
the whole screen (Win+Shift+S), then press Ctrl+V on the page. Check anything marked ⚠, then Save
to add it to your wealth history.

- The picture is read on your computer. It isn't kept or sent anywhere.
- Most slots are known by their position; the 14 free slots at the bottom are matched against item
  art. If you correct a name there, PFS remembers that item's picture.
- Prices are those of the last sync. Items poe.ninja doesn't price count as nothing.
- Only the Currency tab is supported so far.

The slot finding is adapted from [PoE Wealth](https://github.com/dwea0935/PoE-Wealth) (MIT).

## Files (`%APPDATA%\pfs\`)

| File | Contents |
|---|---|
| `config.toml` | All settings, also editable in the app. If it can't be read, the app says so and leaves it as it is |
| `overrides.toml` | Your pins |
| `derived_pins.toml` | Pins kept from FilterBlade imports |
| `categories.toml` | Optional override of `mapping/categories.toml` |
| `stack_limits.toml` | Optional override of `mapping/stack_limits.toml` |
| `ssf\` | Optional overrides of `mapping/ssf/` and your own build profiles |
| `upstream.lock`, `upstream\` | The pinned NeverSink release |
| `bases\` | Active FilterBlade bases and their history |
| `wealth\` | Saved stash values and the item pictures you corrected |
| `snapshots\` | Raw poe.ninja data, 14 days |
| `cache\ninja\` | Last poe.ninja responses and their ETags, for conditional requests |
| `backups\` | Previous `PFS_*` files |
| `history.jsonl`, `changelog.md` | Every sync: a short summary (what reached or left the top tiers, biggest price changes) and every tier move |
| `advice\` | Reports from the optional Claude advisor (`advisor/PROMPT.md`) |

Set `PFS_HOME` to use another data folder (handy for testing).

## Data sources

- poe.ninja's documented economy API (https://poe.ninja/docs/api):
  - exchange overview, `.../poe2/api/economy/exchange/current/overview?league=<L>&type=<T>`,
    for currency-like items (omens come from the `Ritual` category);
  - stash item overview, `.../poe2/api/economy/stash/current/item/overview?league=<L>&type=<T>`,
    for uniques.

  As the docs ask, the app sends a User-Agent naming itself and this repo, revalidates
  responses with ETags instead of re-downloading them, syncs at most once an hour (every 3 h
  by default) and pauses between requests. The docs suggest that apps with many users proxy
  through their own server; that isn't needed for one personal install.
- NeverSink releases: `https://github.com/NeverSinkDev/NeverSink-Filter-for-PoE2`.

poe.ninja only has unique prices while a challenge league is running; until then uniques keep
their NeverSink tiers.

## Development

Working on the code, by hand or with a coding agent? Start with [AGENTS.md](AGENTS.md). Build, test and release
steps are in [docs/RUNBOOK.md](docs/RUNBOOK.md).

```powershell
cargo test --workspace
```

The tests also round-trip every NeverSink filter in your PoE2 filter folder byte for byte. Point
`PFS_TEST_FILTER_DIR` elsewhere to use another folder. These tests fail if the folder holds no
NeverSink filters; [docs/RUNBOOK.md](docs/RUNBOOK.md) shows how to download some.
