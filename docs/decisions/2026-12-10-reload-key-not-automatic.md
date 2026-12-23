# Reload the filter with a key, never automatically

**Date:** 2026-12-10 · **Status:** accepted

## Decision

One press of the reload key sends one `/reloaditemfilter`. PFS never sends it by itself.

## Why

- PoE2 doesn't reload a changed filter, so something has to send the command.
- [GGG's macro rules](https://www.pathofexile.com/developer/docs) say a person must trigger each macro, and each may do one thing. One chat command counts as one thing.
- The same rules name timers, reacting to file changes and reading the screen as triggers that are not allowed. Breaking them can end the accounts of the developer and the users.

We first treated automatic reload as a grey area. Rereading the rules on 2026-12-22 settled it.

## Rejected

- **Reload after the next loading screen.** [MrW Overlay](https://github.com/kadircelebi/mrw-overlay-poe2) does this by watching the game's log. It sends input with no key press.
- **Only tell the user to type the command.** It works and stays as the fallback, but the key is quicker.

## Revisit when

PoE2 reloads changed filters itself, or GGG changes its macro rules.
