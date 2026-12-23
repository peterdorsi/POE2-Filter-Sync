# Report FilterBlade tier differences, don't pin them

**Date:** 2026-12-09 · **Status:** accepted

## Decision

Importing a FilterBlade export lists its tier differences from NeverSink. They become pins only if the user asks (`--pins`, or the checkbox).

## Why

- One export had 129 differences from the nearest NeverSink release, and another had 308 from its exact release. The second set was the same at all seven strictness levels.
- Changes that broad look like FilterBlade's own price tiering, not choices made by hand. Pinning them would freeze old prices.

That reading is an inference. FilterBlade does not mark which moves a person made.

## Rejected

- **Pin every difference:** it would stop price updates for hundreds of items.
- **Ignore differences silently:** a real choice could be lost without the user knowing.

## Revisit when

FilterBlade exports mark the user's own tier changes.
