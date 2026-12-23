# Read the stash from a screenshot the player takes

**Date:** 2026-12-22 · **Status:** accepted

## Decision

The player takes a screenshot and pastes it into the Wealth page. PFS reads it on their computer and leaves doubtful answers blank or marked.

## Why

- It needs no login and doesn't touch the game.
- [GGG's rules](https://www.pathofexile.com/developer/docs) let apps read the screen or clipboard once per key press, if the user knows how the data is used. One paste for one reading fits that.
- A wrong name can swing the total far more than a missing one, so a blank is safer than a guess.

## Rejected

| Method | Why not |
|---|---|
| GGG's official login | GGG is not accepting new apps. PoE2 stash access is also unconfirmed: [PoE Wealth](https://github.com/dwea0935/PoE-Wealth) says there is none yet. |
| Session cookie (`POESESSID`) | It gives full access to the player's account |
| Copying items one at a time | Allowed, but too slow for a whole stash |
| Reading game memory | Against GGG's terms, and can end the account |

PoE Wealth's number reader was also rejected. It misread 2 of 43 counts in our test, one without a warning. Its slot finder is used, under its MIT licence.

## Revisit when

GGG accepts new apps and offers PoE2 stash access.
