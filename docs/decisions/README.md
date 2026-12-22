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

None recorded yet. Good first candidates, each already explained elsewhere in the repo:

- Match uniques to base types by hand and never fetch poe.ninja's builds data ([ssf-research.md](../ssf-research.md))
- Report FilterBlade tier differences instead of pinning them (`base.rs`)
- Leave doubtful stash readings blank instead of guessing (`stash/mod.rs`)
