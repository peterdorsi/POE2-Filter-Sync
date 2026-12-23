# Keep the player's own rules in an imported file

**Date:** 2026-12-10 · **Status:** accepted

## Decision

Every price-tiered filter starts with `Import "PFS_custom.filter" Optional`. The player's rules live in that file, and a sync never changes it.

## Why

[GGG's filter reference](https://www.pathofexile.com/item-filter/about) describes `Import` and `Optional`, but doesn't say whether they work in PoE2. A [2025 forum thread](https://www.pathofexile.com/forum/view-thread/3710331) said they didn't. We tested both in PoE2 on 2026-12-10:

| Test | Result |
|---|---|
| Import a file that styles gold | Gold used the new style, so `Import` works |
| Import a missing file marked `Optional`, then the gold file | The filter loaded and gold kept the style, so `Optional` works |

The first matching rule wins, so an import at the top beats NeverSink's rules and the price tiers.

## Rejected

- **Copy the player's rules into each generated filter:** more code, and easier to lose edits.
- **Use FilterBlade for every change:** it needs an export and import each time. It is still the way to change looks.

## Not tested

- A missing file without `Optional`. Always keep the keyword.
- Imports inside imported files, or from other folders.

## Revisit when

A game patch changes how filters load.
