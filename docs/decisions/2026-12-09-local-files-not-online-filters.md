# Write filters to the local folder, not to GGG's online filters

**Date:** 2026-12-09 · **Status:** accepted

## Decision

Write `.filter` files straight into the PoE2 filter folder. Do not use GGG's item filter API.

## Why

Checked in [GGG's developer docs](https://www.pathofexile.com/developer/docs) on 2026-12-09 and again on 2026-12-22:

- The API can create and update online PoE2 filters, but it needs a registered app. GGG says it is "currently unable to process new applications".
- A desktop app must be a public client. Its login lasts [7 days at most](https://www.pathofexile.com/developer/docs/authorization), so the user would have to sign in every week.
- Local files need no account, and `/reloaditemfilter` loads them.

## Rejected

- **Upload through the API:** see above.
- **GGG's currency exchange feed as the price source.** It is public, covers PoE2 and has [hourly data](https://www.pathofexile.com/developer/docs/reference). It has no uniques, and we would have to turn raw trades into prices ourselves.

## Revisit when

- GGG accepts new applications and allows longer logins for desktop apps.
- poe.ninja stops covering currency. The exchange feed would be the first thing to try.
