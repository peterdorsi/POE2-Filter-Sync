# Decisions

One short file per decision that someone might otherwise undo or argue again. Name it `YYYY-MM-DD-short-title.md`.

Write one when you choose between real alternatives, reject an obvious idea, or accept a trade-off. Skip it for routine changes. Don't rewrite old decisions: add a new file and link the two.

## Template

```markdown
# Title

**Date:** YYYY-MM-DD · **Status:** proposed / accepted / replaced by <file>

## Decision
One or two sentences.

## Why
The facts that settled it, with links or measurements.

## Rejected
Each alternative and why it lost.

## Revisit when
What would change the answer.
```

## Decisions

- [Use poe.ninja as the only price source](2026-12-09-poe-ninja-only-price-source.md)
- [Write filters to the local folder, not to GGG's online filters](2026-12-09-local-files-not-online-filters.md)
- [Report FilterBlade tier differences, don't pin them](2026-12-09-filterblade-differences-not-pinned.md)
- [Keep the player's own rules in an imported file](2026-12-10-custom-rules-through-import.md)
- [Reload the filter with a key, never automatically](2026-12-10-reload-key-not-automatic.md)
- [Read the stash from a screenshot the player takes](2026-12-22-read-stash-from-screenshots.md)

Still to write up, already explained elsewhere in the repo:

- Match uniques to base types by hand and never fetch poe.ninja's builds data ([ssf-research.md](../ssf-research.md))
