# External services

Read before adding or changing any network call. The short version is in [AGENTS.md](../../AGENTS.md).

## poe.ninja

- Use only the documented economy endpoints: https://poe.ninja/docs/api. Its builds and character data is internal, and this project never fetches it.
- Its docs ask clients to identify themselves, revalidate with ETags and go easy on requests. `ninja::client()` and `get_text()` do this, so use them for every call.
- Pause between requests (400 ms today). The app refreshes at most once an hour, whatever the setting says. The CLI has no such limit, so don't loop `pfs sync` or `pfs diff`.
- Prices arrive in the response's primary currency. `divines_per_primary()` converts them. Some responses early in a league have prices but no rates, and reuse a rate from the same run.
- An empty category is normal and keeps current tiers. An empty `Currency` category stops the sync, because nothing can be converted.
- Uniques have prices only while a challenge league is running.
- Automatic league choice skips Standard, Early Access, Hardcore, SSF and Ruthless.

## NeverSink (GitHub)

- Releases come from `NeverSinkDev/NeverSink-Filter-for-PoE2` and are pinned in `upstream.lock`.
- A new release is announced, never installed on its own. The user chooses when to update.
- Release tags and FilterBlade versions don't always match. `nearest_tag()` picks the newest one that isn't newer.
- Calls are unauthenticated, so GitHub's public rate limit applies.

## Item art

- Download only from the two hosts allowed in `art.rs`, accept only PNG or WebP up to 512 KB, and cache each picture.
- poe.ninja moved most item art to its own host in December 2026, as WebP. If new art stops loading, check the host and format first.

## PoE2DB

- Links only. The address is built in `links.rs` from the item name, so the UI can't open any other site.

## GGG

- Use only the documented API: https://www.pathofexile.com/developer/docs. GGG refuses requests for its internal website APIs, and its Terms of Use forbid reverse-engineering other endpoints. That rules out the trade site's item list, however handy it is for checking names.

## Tests

Unit tests must not call the network. Test parsing and conversion on small inline samples.
