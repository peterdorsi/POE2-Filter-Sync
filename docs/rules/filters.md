# Filter rules

Read before changing parsing, tiering, rendering, installing, FilterBlade bases, the SSF filter or `mapping/`. The short version is in [AGENTS.md](../../AGENTS.md).

## Parsing

- `FilterDoc::parse()` then `render()` must be byte-identical. Keep CRLF, the trailing newline and the BOM.
- NeverSink blocks are found by the `$type->X $tier->Y` tag in their header. A FilterBlade export with fewer than 50 tags is refused.
- A disabled block is commented out line by line. It still counts as a block and still holds names.
- Never leave an active block with an empty `BaseType`: it would match every item of its class. `set_base_types()` comments the block out instead.

## Item names

- PoE2 refuses to load a filter with one unknown name. That is why names are added only when the base or poe.ninja lists them, and why SSF names that can't be confirmed are left out with a warning.
- Names from poe.ninja go through `filter_safe_name()` before being adopted.
- A "Runemastered" or "Runeforged" base is adopted only if the base or poe.ninja also lists its plain version. poe.ninja kept "Runemastered Torment Jacket" after GGG renamed it, which broke every trade filter on 2026-12-23. The names left out are shown as a warning.
- An item the base keeps in a non-ladder tier, such as `exhide`, stays there. The user or NeverSink put it there on purpose.
- An item missing from a newer base was probably renamed or removed. It is added back only if poe.ninja still lists it.

## Tiering

`tiering::decide()` applies these in order:

1. A pin wins over everything.
2. No price, or too little trading, keeps the current tier. Uniques check `min_listings`; everything else checks `min_volume`.
3. During league start, items only move up.
4. An item NeverSink rates S or A never falls below C.
5. An item falls at most `max_below_upstream` tiers below NeverSink's own.
6. An item moves at most `max_step` tiers per sync.
7. A move happens now if the price clears the line by `hysteresis_margin`, otherwise after `hysteresis_runs` syncs in a row.

The defaults are in `Config::default()`. The README describes them, so change both together.

## Rendering

- The first matching block wins. Stack rules go ahead of the first block that names one of their items.
- Stack rules lift stacks only into S and A. Lower tiers are left to NeverSink's own stack rules, which rank big stacks by size.
- Only groups in `stack_styles` get stack rules, because other currency drops one at a time.
- `validate()` checks the block count, the set of tags, empty names, duplicate names and a 10% size limit. A failure usually means a real bug, so fix the cause.
- Anything new that the app writes into a filter needs a `# pfs` marker. A block also needs `is_pfs_rule()` to recognise it, or the next sync will treat it as part of the base.

## Installing

- Output names are `<prefix>_<n>_<Strictness>.filter`. NeverSink's and FilterBlade's own files are never written to.
- `install()` backs up existing files before replacing them. `ensure_custom_rules()` creates the player's file once and never changes it.
- `rollback()` restores filter files only. It does not restore `state.json`, so the next sync carries on from the newer tiers.

## FilterBlade bases

- Tier differences are reported, not pinned, unless the user asks. FilterBlade exports often carry its own economy tiering.
- A dry run never imports a dropped export, because an import replaces the base and clears kept pins.
- Compare an export against the NeverSink release it was built on, not the pinned one.

## SSF filter

- It uses no prices and never takes the trade filters' custom rules.
- Rules go in at five places: `Top`, `Craft`, `Late`, `LevelingRare` and `LevelingGear`. The comment at the top of `ssf.rs` says why.
- It depends on NeverSink's `endgame->normalcraft->economy`, `hidelayer/normalmagicendgame`, `leveling->rare->armours` and `leveling->normalmagicremarkable` blocks, its chancing styles, and the styles that `core.toml` names. If NeverSink renames them, the build fails with a warning.
- Record the source of any new item or base in [ssf-research.md](../ssf-research.md).

## Mapping data

- A new poe.ninja category needs an entry in `ninja_types`, usually one in `adopt`, and a label in `GROUPS` in `app/ui/app.js` if it brings a new tier group.
- `stack_limits.toml` was taken once from game data. There is no script in this repo to refresh it.
