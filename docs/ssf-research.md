# SSF filter research (Conquerors of Wraeclast, 2026-12-21)

The facts behind `mapping/ssf/core.toml` and `mapping/ssf/builds/titan-slam.toml`. Every base name in those files was checked against NeverSink 1.0.2 (`PFS_2_Semi-Strict.filter`).

## 1. Uniques worth chancing in SSF
- **How they were picked:** by hand, starting from poe.ninja's SSF ladder page (viewed 2026-12-21), then checked against drop limits on poe2db.
- **Don't automate this.** poe.ninja's API docs (https://poe.ninja/docs/api) say its builds and character data is internal and not for third-party use, partly because players hide their profiles. PFS never fetches it, and no figures from it are kept here.
- **Uniques mapped to bases:** names were mapped to base types using PFS's own poe.ninja unique snapshots. All of them matched.

| Unique | Base | Drop restriction (poe2db) |
|---|---|---|
| Greentusk | Sanctuary Sword | none listed (level 10, leveling) |
| Sanguis Heroum | Staunching Charm | none listed |
| Arakaali's Gift | Antidote Charm | none listed |
| Beira's Anguish | Dousing Charm | none listed |
| Pale Sovereign's Demand | Diamond | unverified (poe2db 404) |
| Heart of the Well | Diamond | **Abyss only** (Lichborn exiles) |
| Nascent Hope | Thawing Charm | none listed |
| Valako's Roar / Ngamahu's Chosen / Breath of the Mountains | Topaz / Ruby / Sapphire Charm | none listed |
| Blood Price | Fierce Greathelm | none listed |
| Amor Mandragora | Changeling Talisman | none listed |
| The Fall of the Axe | Silver Charm | none listed |
| Duskblight | Bold Sabatons | none listed |
| Constricting Command | Viper Cap | none listed |
| Ryslatha's Coil | Ornate Belt | unverified |
| Midnight Braid | Linen Belt | (leveling) |
| Forsaken Bangle | Amethyst Charm | none listed |
| Mageblood | Utility Belt | none listed |
| Lavianga's Spirits | Gargantuan Mana Flask | unverified |
| Ventor's Gamble | Gold Ring | unverified |
| Rite of Passage | Golden Charm | **Azmeri Spirit only** |
| The Black Cat | Grounding Charm | none listed |
| Defiance of Destiny | Jade Amulet | none listed |
| Headhunter | Heavy Belt | none listed |
| Chernobog's Pillar | Blacksteel Tower Shield | unverified |
| Pragmatism | Maji Platemail | **boss only** (The King in the Mists) |
| The Hammer of Faith | Giant Maul | none listed |
| The Brass Dome | Champion Cuirass | none listed |
| Cradle of Blood | Anemic Flask | **league drop only** |
| Svalinn | Crucible Tower Shield | **boss only** (Olroth) |

- **Reading the drop column:** "none listed" means poe2db shows no "Limit … Dropped by" tag. I'm reading that as a global drop, which can be chanced. That's an inference: neither site states it outright. poe2wiki blocked automated reads.
- **Chance rule:** Maxroll's chance guide (updated 2026-12-11) says only global-drop Normal bases can be chanced, and boss-only uniques can't.

## 2. SSF Titans: what they wear
What high-level SSF Titans commonly use.

- **Skills:** Sunder, Forge Hammer, Earthshatter, Infernal Cry, Herald of Ash, Armour Breaker, Shroud, Leap Slam, Seismic Cry.
- **Weapons:** mostly rare two-handed maces: Massive Greathammer, Giant Maul, Ironwood Greathammer, Sacred Maul, Tawhoan Greatclub. Some use a mace and shield: Tawhoan Tower Shield, Blacksteel Tower Shield.
- **Body armour:** Warlord Cuirass, Abyssal Cuirass, Ornate Plate, Champion Cuirass.
- **Helmets:** Imperial Greathelm, Paragon Greathelm, Masked Greathelm, Fierce Greathelm (Blood Price), Warmonger Greathelm.
- **Boots:** Tasalian Greaves, Bulwark Greaves, Totemic Greaves, Vaal Greaves, Veteran Sabatons, Reefsteel Greaves.
- **Gloves:** Massive Mitts, Knightly Mitts, Ornate Mitts, Vaal Mitts, Destroyer Mitts, Titan Mitts.
- **Rings:** Amethyst, Prismatic, Gold, Sapphire, Ruby, Topaz.
- **Amulets:** Jade (often Defiance of Destiny), Gold, Stellar, Amber, Solar, Crimson, Lapis.
- **Belts:** Utility (mostly Mageblood), Heavy, Plate, Ornate.
- **Item level:** mostly 80–81. Boots are mostly 82+. Only a few items were below 75.
  - So the build layer's threshold is item level 80 for the loud style, with 75+ shown.
- **Leveling maces:** the two-handed base with the biggest average hit at each level, from poe2db's base damage (read 2026-12-26). Slams scale with the hit, so that decides, not damage per second.

  | From level | Base | Average hit | Damage per second |
  |---|---|---|---|
  | 4 | Oak Greathammer | 19.5 | 20.5 |
  | 11 | Forge Maul | 26 | 28.6 |
  | 16 | Studded Greatclub | 35 | 40.3 |
  | 22 | Cultist Greathammer | 41.5 | 43.6 |
  | 28 | Temple Maul | 49 | 58.8 |
  | 33 | Leaden Greathammer | 62.5 | 68.8 |
  | 45 | Pointed Maul | 77.5 | 85.3 |
  | 50 | Totemic Greatclub | 83.5 | 91.9 |
  | 54 | Greatmace | 93.5 | 102.9 |
  | 61 | Giant Maul | 130 | 130 |

  - **Left out:** Heavy Greathammer, Solemn Maul and Disintegrating Maul. poe2db still lists them, but GGG's 1.0 item filter notes ([mirror](https://pathofexile.gg/full-release-item-filter-information)) list them as removed. Also Snakewood Greathammer (level 45, average hit 81): only poe2db names it.
  - **Greatmace** is new in those notes, so it's in `extra_names`: NeverSink 1.0.3 doesn't list it.
- **Leveling armour:** the pure armour base with the most armour at each level, from poe2db (read 2026-12-26). The number is the level it starts at.
  - **Body:** Fur Plate 4, Iron Cuirass 11, Raider Plate 16, Maraketh Cuirass 20, Steel Plate 27, Full Plate 33, Vaal Cuirass 37, Juggernaut Plate 45, Chieftain Cuirass 50, Colosseum Plate 54, Champion Cuirass 58, Glorious Plate 61.
  - **Helmet:** Soldier 12, Wrapped 16, Spired 27, Elite 33, Warrior 36, Commander 45, Fierce 51, Sentinel 54, Goliath 58, Guardian 61 (all Greathelm).
  - **Gloves:** Riveted 11, Tempered 16, Bolstered 27, Moulded 33, Detailed 45, Titan 54, Destroyer 61 (all Mitts).
  - **Boots:** Iron 11, Bronze 16, Trimmed 27, Stone 33, Reefsteel 45, Monument 54, Totemic 61 (all Greaves).
  - **In `extra_names`,** because NeverSink 1.0.3 doesn't list them: Colosseum Plate (new in GGG's notes), Juggernaut Plate and Commander Greathelm. All three are also in [Screamheart's SSF filter](https://pathofexile2.com/item-filter/QZZRA1uZ) for 1.0.1, published on GGG's site.
  - **Left out:** the bases GGG's notes list as removed (Elegant Plate, Heavy Plate, Stone Cuirass, Elegant and Noble Greathelm, Ancient and Feathered Mitts, Elegant and Carved Greaves). Also names that only poe2db lists: Barbarian Plate, Rugged Cuirass, Sandsworn Cuirass, Corroded, Mercenary and Homeguard Greathelm, Plated and Elegant Mitts, Plated and Lionheart Greaves.
- **Magic boots, area 33-64:** movement speed rolls reach 20% at level 33 and 25% at 46 ([Maxroll](https://maxroll.gg/poe2/getting-started/comprehensive-league-start-leveling-guide)), but NeverSink stops highlighting Magic boots at area 32.
- **Faded rares, area 16-64:** the idea and the starting level come from Screamheart's filter. Shields, one-hand maces and talismans aren't faded, because some Titans use them.
- **Ultimate Flasks, area 65-74:** NeverSink has a rule for them (`endgame->flasks earlymappinglifemana`, area 65-67), but Semi-Strict switches it off. Area 74 is a tier 10 map; that limit is our choice.

## 3. What NeverSink Semi-Strict already does
- **Normal and Magic gear in maps (area level 65+) is hidden** (`hidelayer->normalmagicendgame`), apart from the bases and exceptional items that earlier rules show.
- **Rares in maps:** rares not caught by the rare rules are hidden (`hidelayer->raresendgame`).
- **Hidden crafting supplies:** only Scroll of Wisdom and the Alchemy, Artificer's, Regal and Transmutation Shards. Everything else shows.
- **Normal/Magic jewellery** already shows (`endgame->jewellery`). The SSF rule for it is only a safety net.
- **Chancing blocks:** `chances` ships switched off. `chancea` and `chanceany` are on, with a short list. The SSF filter adds its own rules in the same styles and leaves these blocks alone.
- **Weapon hider:** `conditionalhiders->crafting hideweaponsbytype` ships commented out. The Normal/Magic hide layer already hides that gear in maps, so the build layer doesn't need it.

## 4. Forgemark materials (league crafting)
- **Names**, from 1.0 reforging guides (pathofexile.gg, timesaver.gg, gamingcy, outputlag):

  | Used on | Materials |
  |---|---|
  | Weapons and quivers | Crimson Iron, Sanguine Iron, Sovereign Iron |
  | Armour and belts | Scarlet Hide, Incurable Hide, Undying Hide |
  | Rings and amulets | Vermilion Gold, Auric Gold, Eternal Gold |
  | Jewels | Raw Bloodstone |
  | Upgrade materials, gear up to item level 35 (renamed in 1.0.0c) | Sanguar Resin, Sanguar Thread, Sanguar Oil |

- **Already in NeverSink 1.0.2,** in the `xenotiering` group, together with the Bloodvials and Mark of Silas. The SSF filter leaves them to NeverSink's tiers; the trade filters use poe.ninja's `Forgemarks` prices.
- **Names checked:** all 13 have a poe2db page that calls them Stackable Currency (2026-12-21); a made-up name returns 404.
- **Matching:** exact. PoE2 rejects a whole filter over one unknown name, so PFS leaves out any name it can't confirm.

## 5. Not verified
- Whether Pale Sovereign's Demand, Ryslatha's Coil, Lavianga's Spirits, Chernobog's Pillar, Ventor's Gamble and Hysseg's Claw can drop globally (poe2db returned 404).
- The SSF filter in game.
- Whether chancing a Diamond can make a unique jewel. Diamond is left out of the chance list.

## Sources
- poe.ninja builds, SSF Conquerors of Wraeclast: https://poe.ninja/poe2/builds/conquerorsofwraeclastssf
- Maxroll, best uniques to chance (2026-12-11): https://maxroll.gg/poe2/meta/best-unique-items-to-chance
- Maxroll, best leveling uniques (2026-12-13): https://maxroll.gg/poe2/meta/the-best-leveling-uniques
- poe2db unique pages (drop limits): https://poe2db.tw/us/
- ExpCarry SSF guide (0.5.4f, 2026-08-13): https://expcarry.com/poe-2-ssf-guide-progression-crafting-target-farming
- Forgemarks: https://pathofexile.gg/conquerors-of-wraeclast-reforging-guide/ · https://timesaver.gg/blog/poe2-reforging-crimson-iron-bloodvials-1-0 · https://outputlag.com/guides/path-of-exile-2-forgemarks-crimson-copper-iron-reforging/
