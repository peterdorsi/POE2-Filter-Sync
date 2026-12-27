//! The SSF filter: a NeverSink base at its own tiers (no prices) plus a core SSF
//! layer and one build layer, both from TOML lists. See `docs/ssf-research.md`.
//!
//! Rules go in at five places, because the first matching block wins:
//! - `Top`: ahead of everything (supplies, the best chance bases, socketables);
//! - `Craft`: after NeverSink's exceptional items, ahead of its crafting bases;
//! - `Late`: just ahead of its endgame hide layer, so NeverSink's louder styles
//!   for high-tier unidentified items still win;
//! - `LevelingRare`: just ahead of its plain leveling rules for rare armour and weapons, for the same reason;
//! - `LevelingGear`: just ahead of its leveling rules for Normal and Magic jewellery and boots.

use crate::config::Paths;
use crate::parse::{Block, FilterDoc, Segment, PFS_SSF};
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const DEFAULT_CORE: &str = include_str!("../../../mapping/ssf/core.toml");
/// Build profiles that ship with the app: id -> TOML.
const BUNDLED_BUILDS: [(&str, &str); 1] =
    [("titan-slam", include_str!("../../../mapping/ssf/builds/titan-slam.toml"))];

#[derive(Debug, Clone, Deserialize)]
pub struct ChanceBase {
    pub base: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Chance {
    pub chances: Vec<ChanceBase>,
    pub chancea: Vec<ChanceBase>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LevelingChance {
    pub max_area_level: u32,
    pub bases: Vec<ChanceBase>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Supplies {
    pub comment: String,
    pub basetypes: Vec<String>,
    pub style: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Gear {
    pub comment: String,
    #[serde(default)]
    pub classes: Vec<String>,
    #[serde(default)]
    pub bases: Vec<String>,
    pub rarity: Vec<String>,
    pub min_ilvl: Option<u32>,
    pub min_area_level: Option<u32>,
    /// Up to `LAST_LEVELING_AREA`, the rule goes with NeverSink's leveling rules.
    pub max_area_level: Option<u32>,
    pub style: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Core {
    /// Real item names that neither NeverSink nor poe.ninja lists yet.
    #[serde(default)]
    pub extra_names: Vec<String>,
    pub chance: Chance,
    pub leveling_chance: LevelingChance,
    #[serde(default)]
    pub supplies: Vec<Supplies>,
    #[serde(default)]
    pub gear: Vec<Gear>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Bases {
    /// `"all-above"`: every base of the highlights listed before this one.
    Keyword(String),
    List(Vec<String>),
}

#[derive(Debug, Clone, Deserialize)]
pub struct Highlight {
    pub comment: String,
    pub style: String,
    #[serde(default)]
    pub rarity: Vec<String>,
    pub min_ilvl: Option<u32>,
    #[serde(default)]
    pub classes: Vec<String>,
    pub bases: Bases,
}

/// The best bases for each stretch of area levels, while leveling.
#[derive(Debug, Clone, Deserialize)]
pub struct Leveling {
    pub comment: String,
    pub style: String,
    pub steps: Vec<LevelStep>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LevelStep {
    pub from: u32,
    pub to: u32,
    pub bases: Vec<String>,
}

/// Rares the build can't use, made less visible while leveling. They are never hidden.
#[derive(Debug, Clone, Deserialize)]
pub struct Fade {
    pub comment: String,
    pub style: String,
    pub from: u32,
    pub to: u32,
    pub classes: Vec<String>,
    /// Only pieces without any armour value (evasion, energy shield or both).
    #[serde(default)]
    pub without_armour: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Style {
    pub text: Option<Vec<u32>>,
    pub border: Option<Vec<u32>>,
    pub background: Option<Vec<u32>>,
    pub size: Option<u32>,
    pub sound: Option<Vec<u32>>,
    pub icon: Option<String>,
    pub effect: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Build {
    pub name: String,
    #[serde(default)]
    pub highlight: Vec<Highlight>,
    #[serde(default)]
    pub leveling: Vec<Leveling>,
    #[serde(default)]
    pub fade: Vec<Fade>,
    #[serde(default)]
    pub styles: BTreeMap<String, Style>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Top,
    Craft,
    Late,
    LevelingRare,
    LevelingGear,
}

/// NeverSink's leveling rules stop here; its endgame rules start one level up.
const LAST_LEVELING_AREA: u32 = 64;

/// The bundled core list, or `ssf\core.toml` in the data folder.
pub fn load_core(paths: &Paths) -> Result<Core> {
    let p = paths.ssf_dir().join("core.toml");
    let text = if p.exists() { std::fs::read_to_string(&p)? } else { DEFAULT_CORE.to_string() };
    toml::from_str(&text).with_context(|| format!("parsing {}", p.display()))
}

/// Build profile ids: the bundled ones plus `ssf\builds\*.toml` in the data folder.
pub fn list_builds(paths: &Paths) -> Vec<String> {
    let mut ids: BTreeSet<String> = BUNDLED_BUILDS.iter().map(|(id, _)| id.to_string()).collect();
    if let Ok(rd) = std::fs::read_dir(paths.ssf_dir().join("builds")) {
        for p in rd.flatten().map(|e| e.path()) {
            if p.extension().and_then(|x| x.to_str()) == Some("toml") {
                ids.extend(p.file_stem().and_then(|s| s.to_str()).map(str::to_string));
            }
        }
    }
    ids.into_iter().collect()
}

/// A build profile by id; an empty id means no build layer. Your own file wins over a bundled one.
pub fn load_build(paths: &Paths, id: &str) -> Result<Option<Build>> {
    let id = id.trim();
    if id.is_empty() {
        return Ok(None);
    }
    if !list_builds(paths).iter().any(|b| b == id) {
        bail!("no SSF build profile called {id:?}");
    }
    let p = paths.ssf_dir().join("builds").join(format!("{id}.toml"));
    let text = if p.exists() {
        std::fs::read_to_string(&p)?
    } else {
        BUNDLED_BUILDS.iter().find(|(b, _)| *b == id).map(|(_, t)| t.to_string()).unwrap_or_default()
    };
    toml::from_str(&text).map(Some).with_context(|| format!("parsing SSF build {id}"))
}

fn quoted(names: &[String]) -> String {
    names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" ")
}

/// Style lines of the base's block for `"<type> <tier>"`, switched off or not.
fn template_style(doc: &FilterDoc, key: &str) -> Result<Vec<String>> {
    let (ty, tier) = key.split_once(' ').with_context(|| format!("style {key:?} should be \"<type> <tier>\""))?;
    let block = doc
        .blocks()
        .find(|b| b.tag.as_ref().is_some_and(|t| t.ty == ty && t.tier == tier))
        .with_context(|| format!("the base filter has no {ty}/{tier} block to copy a style from"))?;
    Ok(block
        .lines
        .iter()
        .skip(1)
        .map(|l| l.trim_start_matches('#').trim().to_string())
        .filter(|l| ["Set", "Play", "MinimapIcon"].iter().any(|p| l.starts_with(p)))
        .collect())
}

fn nums(v: &[u32]) -> String {
    v.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")
}

fn style_lines(s: &Style) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(s.size.map(|n| format!("SetFontSize {n}")));
    out.extend(s.text.as_deref().map(|c| format!("SetTextColor {}", nums(c))));
    out.extend(s.border.as_deref().map(|c| format!("SetBorderColor {}", nums(c))));
    out.extend(s.background.as_deref().map(|c| format!("SetBackgroundColor {}", nums(c))));
    out.extend(s.sound.as_deref().map(|c| format!("PlayAlertSound {}", nums(c))));
    out.extend(s.effect.as_ref().map(|e| format!("PlayEffect {e}")));
    out.extend(s.icon.as_ref().map(|i| format!("MinimapIcon {i}")));
    out
}

struct Rules {
    known: HashSet<String>,
    skipped: BTreeSet<String>,
    out: Vec<(Place, Block)>,
}

impl Rules {
    /// PoE2 rejects the whole filter over an unknown item name, so those are left out and reported.
    fn known(&mut self, names: &[String]) -> Vec<String> {
        let mut keep = Vec::new();
        for n in names {
            if !self.known.contains(n) {
                self.skipped.insert(n.clone());
            } else if !keep.contains(n) {
                keep.push(n.clone());
            }
        }
        keep
    }

    fn show(&mut self, place: Place, comment: &str, conditions: Vec<String>, style: Vec<String>) {
        let mut lines = vec![format!("Show {PFS_SSF} {}", comment.replace(['\r', '\n'], " "))];
        lines.extend(conditions.into_iter().chain(style).map(|l| format!("\t{l}")));
        self.out.push((place, Block { lines, tag: None }));
    }

    fn chance(&mut self, place: Place, label: &str, bases: &[ChanceBase], max_area: Option<u32>, style: Vec<String>) {
        let names: Vec<String> = bases.iter().map(|b| b.base.clone()).collect();
        let names = self.known(&names);
        if names.is_empty() {
            return;
        }
        let mut c = vec!["Mirrored False".to_string(), "Corrupted False".into(), "Rarity Normal".into()];
        c.extend(max_area.map(|a| format!("AreaLevel <= {a}")));
        c.push(format!("BaseType == {}", quoted(&names)));
        self.show(place, label, c, style);
    }

    fn build(&mut self, b: &Build) -> Result<()> {
        let mut above: Vec<String> = Vec::new();
        for h in &b.highlight {
            let names = match &h.bases {
                Bases::List(v) => v.clone(),
                Bases::Keyword(k) if k == "all-above" => above.clone(),
                Bases::Keyword(k) => bail!("SSF build {}: bases must be a list or \"all-above\", not {k:?}", b.name),
            };
            above.extend(names.iter().cloned());
            let names = self.known(&names);
            if names.is_empty() {
                continue;
            }
            let style = b.styles.get(&h.style).with_context(|| format!("SSF build {}: no style {:?}", b.name, h.style))?;
            // Rares and craftable Normal/Magic items go in at different places.
            let (rare, plain): (Vec<String>, Vec<String>) = h.rarity.iter().cloned().partition(|x| x == "Rare");
            let mut parts = Vec::new();
            if h.rarity.is_empty() {
                parts.push((Place::Top, vec![]));
            }
            if !plain.is_empty() {
                parts.push((Place::Craft, plain));
            }
            if !rare.is_empty() {
                parts.push((Place::Late, rare));
            }
            for (place, rarity) in parts {
                let mut c = Vec::new();
                if place == Place::Craft {
                    c.extend(["Mirrored False".to_string(), "Corrupted False".into()]);
                }
                if !rarity.is_empty() {
                    c.push(format!("Rarity {}", rarity.join(" ")));
                }
                c.extend(h.min_ilvl.map(|n| format!("ItemLevel >= {n}")));
                if !h.classes.is_empty() {
                    c.push(format!("Class == {}", quoted(&h.classes)));
                }
                c.push(format!("BaseType == {}", quoted(&names)));
                self.show(place, &format!("{}: {}", b.name, h.comment), c, style_lines(style));
            }
        }
        Ok(())
    }

    /// Goes in after the chance bases, so a base worth chancing keeps that style.
    fn leveling(&mut self, b: &Build) -> Result<()> {
        for l in &b.leveling {
            let style = b.styles.get(&l.style).with_context(|| format!("SSF build {}: no style {:?}", b.name, l.style))?;
            for s in &l.steps {
                let names = self.known(&s.bases);
                if names.is_empty() {
                    continue;
                }
                let rare = if s.to <= LAST_LEVELING_AREA { Place::LevelingRare } else { Place::Late };
                for (place, rarity) in [(Place::Craft, "Normal Magic"), (rare, "Rare")] {
                    let mut c = Vec::new();
                    if place == Place::Craft {
                        c.extend(["Mirrored False".to_string(), "Corrupted False".into()]);
                    }
                    c.push(format!("Rarity {rarity}"));
                    c.push(format!("AreaLevel >= {}", s.from));
                    c.push(format!("AreaLevel <= {}", s.to));
                    c.push(format!("BaseType == {}", quoted(&names)));
                    self.show(place, &format!("{}: {}", b.name, l.comment), c, style_lines(style));
                }
            }
        }
        Ok(())
    }

    /// Goes in after the leveling bases, so a rare on the right base is never faded.
    fn fade(&mut self, b: &Build) -> Result<()> {
        for f in &b.fade {
            let style = b.styles.get(&f.style).with_context(|| format!("SSF build {}: no style {:?}", b.name, f.style))?;
            if f.to > LAST_LEVELING_AREA || f.classes.is_empty() {
                bail!("SSF build {}: a fade needs classes and must stop at area level {LAST_LEVELING_AREA}", b.name);
            }
            let mut c = vec!["Rarity Rare".to_string()];
            c.push(format!("AreaLevel >= {}", f.from));
            c.push(format!("AreaLevel <= {}", f.to));
            if f.without_armour {
                c.push("BaseArmour 0".into());
            }
            c.push(format!("Class == {}", quoted(&f.classes)));
            self.show(Place::LevelingRare, &format!("{}: {}", b.name, f.comment), c, style_lines(style));
        }
        Ok(())
    }
}

fn segment_of(doc: &FilterDoc, want: impl Fn(&Block) -> bool) -> Option<usize> {
    doc.segments.iter().position(|s| matches!(s, Segment::Block(b) if want(b)))
}

/// Add the SSF layers to a rendered base. Returns the new filter and the names left out as unknown.
pub fn apply(doc: &FilterDoc, core: &Core, build: Option<&Build>, known: &HashSet<String>) -> Result<(FilterDoc, Vec<String>)> {
    let mut all_known = known.clone();
    all_known.extend(doc.all_base_type_names());
    all_known.extend(core.extra_names.iter().cloned());
    let mut r = Rules { known: all_known, skipped: BTreeSet::new(), out: Vec::new() };

    r.chance(Place::Top, "chance bases, top", &core.chance.chances, None, template_style(doc, "chancing chances")?);
    for s in &core.supplies {
        let names = r.known(&s.basetypes);
        if !names.is_empty() {
            let c = vec!["Class == \"Stackable Currency\"".to_string(), format!("BaseType == {}", quoted(&names))];
            r.show(Place::Top, &s.comment, c, template_style(doc, &s.style)?);
        }
    }
    if let Some(b) = build {
        r.build(b)?;
    }
    r.chance(Place::Craft, "chance bases", &core.chance.chancea, None, template_style(doc, "chancing chancea")?);
    let lv = &core.leveling_chance;
    r.chance(
        Place::Craft,
        "chance bases for leveling uniques",
        &lv.bases,
        Some(lv.max_area_level),
        template_style(doc, "chancing chanceany")?,
    );
    if let Some(b) = build {
        r.leveling(b)?;
        r.fade(b)?;
    }
    for g in &core.gear {
        let names = r.known(&g.bases);
        if names.is_empty() && (!g.bases.is_empty() || g.classes.is_empty()) {
            continue; // Without a base or class the rule would match everything.
        }
        let mut c = vec![
            "Mirrored False".to_string(),
            "Corrupted False".into(),
            format!("Rarity {}", g.rarity.join(" ")),
        ];
        c.extend(g.min_ilvl.map(|n| format!("ItemLevel >= {n}")));
        c.extend(g.min_area_level.map(|n| format!("AreaLevel >= {n}")));
        c.extend(g.max_area_level.map(|n| format!("AreaLevel <= {n}")));
        if !g.classes.is_empty() {
            c.push(format!("Class == {}", quoted(&g.classes)));
        }
        if !names.is_empty() {
            c.push(format!("BaseType == {}", quoted(&names)));
        }
        let leveling = g.max_area_level.is_some_and(|n| n <= LAST_LEVELING_AREA);
        let place = if leveling { Place::LevelingGear } else { Place::Late };
        r.show(place, &g.comment, c, template_style(doc, &g.style)?);
    }

    let first = segment_of(doc, |_| true).context("the base filter has no rules")?;
    let craft = segment_of(doc, |b| b.tag.as_ref().is_some_and(|t| t.ty == "endgame->normalcraft->economy"))
        .context("the base filter has no endgame->normalcraft->economy section")?;
    let late = segment_of(doc, |b| b.tag.as_ref().is_some_and(|t| t.ty == "hidelayer" && t.tier == "normalmagicendgame"))
        .context("the base filter has no hidelayer/normalmagicendgame rule")?;
    let leveling_rare = segment_of(doc, |b| b.tag.as_ref().is_some_and(|t| t.ty == "leveling->rare->armours"))
        .context("the base filter has no leveling->rare->armours section")?;
    let leveling_gear = segment_of(doc, |b| b.tag.as_ref().is_some_and(|t| t.ty == "leveling->normalmagicremarkable"))
        .context("the base filter has no leveling->normalmagicremarkable section")?;

    let mut segments = Vec::with_capacity(doc.segments.len() + r.out.len() * 2);
    for (i, seg) in doc.segments.iter().enumerate() {
        let places = [
            (first, Place::Top),
            (craft, Place::Craft),
            (late, Place::Late),
            (leveling_rare, Place::LevelingRare),
            (leveling_gear, Place::LevelingGear),
        ];
        for (at, place) in places {
            if i == at {
                for (_, b) in r.out.iter().filter(|(p, _)| *p == place) {
                    segments.push(Segment::Block(b.clone()));
                    segments.push(Segment::Line(String::new()));
                }
            }
        }
        segments.push(seg.clone());
    }
    let mut out = doc.clone();
    out.segments = segments;
    Ok((out, r.skipped.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;
    use crate::tiering::Assignment;
    use std::collections::HashMap;

    const BASE: &str = "\
# VERSION: 1\n\n\
Show # $type->exotic->exceptional $tier->x\n\tSockets >= 3\n\tSetFontSize 45\n\n\
#Show # $type->chancing $tier->chances\n#\tRarity Normal\n#\tSetFontSize 45\n#\tPlayEffect Red\n\n\
Show # $type->chancing $tier->chancea\n\tRarity Normal\n\tBaseType == \"Heavy Belt\" \"Utility Belt\" \"Giant Maul\"\n\tSetFontSize 44\n\n\
Show # $type->chancing $tier->chanceany\n\tBaseType == \"Linen Belt\"\n\tSetFontSize 40\n\n\
Show # $type->endgame->normalcraft->economy $tier->group1t1\n\tBaseType == \"Warlord Cuirass\"\n\tSetFontSize 41\n\n\
Show # $type->endgame->normalcraft->any $tier->t2onlevel\n\tBaseType == \"Gold Ring\"\n\tSetFontSize 39\n\n\
Hide # $type->hidelayer $tier->normalmagicendgame\n\tRarity Normal Magic\n\n\
Show # $type->currency $tier->c\n\tBaseType == \"Regal Shard\"\n\tSetFontSize 42\n\n\
Show # $type->currency $tier->e\n\tBaseType == \"Chance Shard\"\n\tSetFontSize 40\n\n\
Show # $type->leveling->rare->universal $tier->highertier3\n\tRarity Rare\n\tSetFontSize 45\n\n\
Show # $type->leveling->rare->armours $tier->ar\n\tRarity Rare\n\tBaseType == \"Steel Plate\"\n\tSetFontSize 40\n\n\
Show # $type->leveling->rare->weapons $tier->twohandmaces\n\tRarity Rare\n\tClass == \"Two Hand Maces\"\n\tSetFontSize 40\n\n\
Show # $type->leveling->normalmagicremarkable $tier->earlyboots\n\tRarity Magic\n\tClass == \"Boots\"\n\tAreaLevel <= 32\n\tSetFontSize 42\n\n\
#Show # $type->endgame->flasks $tier->earlymappinglifemana\n#\tBaseType == \"Ultimate Life Flask\"\n#\tSetFontSize 40\n\n\
Show # $type->leveling->normalmagic->weapons $tier->x\n\tBaseType == \"Forge Maul\"\n\tSetFontSize 38\n";

    fn rendered() -> (FilterDoc, FilterDoc) {
        let base = FilterDoc::parse(BASE);
        let (prices, groups) = (HashMap::new(), BTreeMap::new());
        let opts = render::RenderOptions {
            prices: &prices,
            group_prices: &groups,
            ex_per_div: 0.0,
            price_comments: false,
            stamp: vec!["ssf".into()],
            stacks: None,
            import: Some("PFS_SSF_custom.filter".into()),
        };
        let plain = render::apply(&base, &Assignment::default(), &opts);
        (base, plain)
    }

    #[test]
    fn bundled_lists_parse() {
        let core: Core = toml::from_str(DEFAULT_CORE).unwrap();
        assert!(core.chance.chances.iter().any(|c| c.base == "Utility Belt"));
        for (id, text) in BUNDLED_BUILDS {
            let b: Build = toml::from_str(text).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(b.highlight.iter().all(|h| b.styles.contains_key(&h.style)), "{id}");
            assert!(b.fade.iter().all(|f| b.styles.contains_key(&f.style)), "{id}");
            for l in &b.leveling {
                assert!(b.styles.contains_key(&l.style), "{id}");
                // No gap and no overlap between steps.
                assert!(l.steps.iter().all(|s| s.from <= s.to && !s.bases.is_empty()), "{id}");
                assert!(l.steps.windows(2).all(|w| w[0].to + 1 == w[1].from), "{id}");
            }
        }
    }

    #[test]
    fn layers_go_in_order_and_strip_cleanly() {
        let (base, plain) = rendered();
        let core: Core = toml::from_str(DEFAULT_CORE).unwrap();
        let build: Build = toml::from_str(BUNDLED_BUILDS[0].1).unwrap();
        let (out, skipped) = apply(&plain, &core, Some(&build), &HashSet::new()).unwrap();
        render::validate(&base, &out, &[]).unwrap();
        render::check_import(&out, Some("PFS_SSF_custom.filter")).unwrap();
        let text = out.render();
        assert!(!text.contains("PFS_custom.filter"));

        let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("missing {s}"));
        assert!(at("pfs-ssf chance bases, top") < at("exotic->exceptional"));
        assert!(at("exotic->exceptional") < at("pfs-ssf Titan slam: Top bases"));
        assert!(at("pfs-ssf Titan slam: Top bases") < at("normalcraft->economy"));
        assert!(at("normalcraft->economy") < at("pfs-ssf Titan slam: Rares"));
        assert!(at("pfs-ssf Titan slam: Rares") < at("tier->normalmagicendgame"));

        // Leveling bases: after the chance bases; rares after NeverSink's louder leveling rares.
        assert!(at("pfs-ssf chance bases for leveling") < at("pfs-ssf Titan slam: Best two-handed mace"));
        let forge: Vec<_> = out
            .blocks()
            .filter(|b| b.lines[0].contains("Best two-handed mace") && b.lines.iter().any(|l| l.contains("Forge Maul")))
            .collect();
        assert_eq!(forge.len(), 2);
        assert!(forge.iter().all(|b| b.lines.contains(&"\tAreaLevel <= 15".to_string())));
        let rare = at(&forge[1].lines.join("\n"));
        assert!(at("rare->universal $tier->highertier3") < rare && rare < at("rare->armours $tier->ar"));

        // Fades come after every leveling base; the map flasks and later boots land in their sections.
        let last_step = text.rfind("for this level").unwrap();
        let fade = at("pfs-ssf Titan slam: Rare weapons a slam Titan can't use");
        assert!(last_step < fade && fade < at("rare->armours $tier->ar"));
        assert!(at("BaseArmour 0") < at("rare->armours $tier->ar"));
        let boots = at("pfs-ssf Magic boots");
        assert!(at("rare->weapons $tier->twohandmaces") < boots && boots < at("$tier->earlyboots"));
        let flasks = out.blocks().find(|b| b.lines[0].contains("Ultimate Flasks")).unwrap();
        assert_eq!(flasks.base_types().unwrap(), ["Ultimate Life Flask"]);
        assert!(flasks.lines.contains(&"\tSetFontSize 40".to_string()));
        assert!(at("pfs-ssf Ultimate Flasks") < at("tier->normalmagicendgame"));

        // The switched-off block's style is used, without its '#'.
        let top = out.blocks().find(|b| b.lines[0].contains("chance bases, top")).unwrap();
        assert_eq!(top.base_types().unwrap(), ["Utility Belt", "Heavy Belt"]);
        assert!(top.lines.contains(&"\tPlayEffect Red".to_string()));
        // Unknown names never reach the filter.
        assert!(skipped.contains(&"Imperial Greathelm".to_string()));
        assert!(!text.contains("Imperial Greathelm"));

        // Stripping our own output gives the base back.
        let mut again = FilterDoc::parse(&text);
        again.strip_pfs_lines();
        assert_eq!(again.render(), BASE);
    }

    #[test]
    fn no_build_means_only_the_core_layer() {
        let (_, plain) = rendered();
        let core: Core = toml::from_str(DEFAULT_CORE).unwrap();
        let (out, _) = apply(&plain, &core, None, &HashSet::new()).unwrap();
        let text = out.render();
        assert!(text.contains("pfs-ssf chance bases"));
        assert!(!text.contains("Titan slam"));
    }
}
