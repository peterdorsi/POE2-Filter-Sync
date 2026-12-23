# Use poe.ninja as the only price source

**Date:** 2026-12-09 · **Status:** accepted

## Decision

Take all prices from poe.ninja. Do not fill gaps from another site.

## Why

poe.ninja has a [documented API](https://poe.ninja/docs/api) with published usage rules. We compared two others on Standard, before the 1.0 league started:

| | poe2scout (2026-12-09) | poe.watch (2026-12-10) |
|---|---|---|
| Actively traded items both price | 393 | 270 |
| Within 25% of poe.ninja | 55% | 63% |
| 2× or more apart | 15% | 7% |
| Gaps it could fill | 50 of 104, mostly rarely traded | About 50 of 90, of which about 9 were not marked low confidence |
| Unique prices on Standard | None | None for PoE2 |
| Terms and limits | None found | API not documented |

When two sources disagree, nothing says which is right.

## Rejected

- **poe2scout and poe.watch:** little gain for another source to maintain.
- **Fetching RePoE's game data at run time.** We took stack limits from it once, into `mapping/stack_limits.toml`, so the app doesn't depend on it.
- **Sampling GGG's trade site.** Its [terms](https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy) ban automated software on the website.

## Revisit when

- poe.ninja closes its API or drops a category we tier.
- A challenge league shows large gaps. These comparisons used Standard only.
