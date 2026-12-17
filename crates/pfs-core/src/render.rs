//! Apply a tier assignment to a base filter, annotate and validate it.

use crate::parse::{Block, FilterDoc, Segment, PFS_IMPORT, PFS_MARK, PFS_STACK};
use crate::tiering::{ladder_index, Assignment, Price, LADDER};
use anyhow::{bail, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub struct RenderOptions<'a> {
    pub prices: &'a HashMap<String, Price>,
    /// Per-group prices (uniques by base type); used instead of `prices` for that group.
    pub group_prices: &'a BTreeMap<String, HashMap<String, Price>>,
    pub ex_per_div: f64,
    pub price_comments: bool,
    pub stamp: Vec<String>,
    /// Add stack rules (`StackSize >= N`) that show stacks of cheaper items in a higher tier.
    pub stacks: Option<StackOptions<'a>>,
    /// The player's own rules file (in the filter folder), imported ahead of every rule.
    pub import: Option<String>,
}

/// The line that imports the player's own rules; `Optional` skips a missing file.
pub fn import_line(file: &str) -> String {
    format!("Import \"{file}\" Optional")
}

pub struct StackOptions<'a> {
    /// NeverSink groups whose items drop in stacks (their blocks have a `StackSize`
    /// condition) -> the tier group whose looks a stack uses when the item isn't
    /// in a tier group of its own. Only these items get stack rules: other
    /// currency drops one at a time.
    pub styles: &'a BTreeMap<String, String>,
    /// Stack sizes to try, e.g. 3, 5, 10, 20.
    pub sizes: &'a [u32],
    /// Type -> tier letter -> minimum value in divines (same as for tiering).
    pub thresholds: &'a BTreeMap<String, BTreeMap<String, f64>>,
    /// Items traded less than this keep no stack rules (their price is unreliable).
    pub min_volume: f64,
    /// Largest stack each item drops in; sizes above it are skipped. Unlisted items have no cap.
    pub limits: &'a BTreeMap<String, u32>,
}

/// "Show stacks of N or more of these items with the style of `tier`."
#[derive(Debug, Clone, PartialEq)]
pub struct StackRule {
    pub ty: String,
    pub tier: String,
    pub size: u32,
    pub names: Vec<String>,
}

/// For each item, the smallest listed stack size whose total value reaches each higher tier.
/// A rule is kept only when it needs a smaller stack than the rule for the tier above it,
/// so a big stack of Divine Orbs reaches S while a smaller one reaches A.
/// Items that drop in stacks: the names in blocks of `styles` groups that have a
/// `StackSize` condition (switched-off blocks included) -> their NeverSink group.
fn stack_dropping(doc: &FilterDoc, styles: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for b in doc.blocks() {
        let Some(tag) = &b.tag else { continue };
        if !styles.contains_key(&tag.ty) || b.is_pfs_stack() {
            continue;
        }
        if !b.lines.iter().any(|l| l.trim_start_matches(['#', ' ', '\t']).starts_with("StackSize")) {
            continue;
        }
        for n in b.base_types().unwrap_or_default() {
            out.entry(n).or_insert_with(|| tag.ty.clone());
        }
    }
    out
}

/// Stack rules only lift a stack into the top tiers (S and A). They come before
/// NeverSink's own stack rules, which rank big stacks of these items by size, so a
/// lower look would override a bigger stack's stronger NeverSink look.
const STACK_TOP_TIERS: usize = 2;

fn stack_rules(
    desired: &BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    prices: &HashMap<String, Price>,
    so: &StackOptions,
    stackable: &BTreeMap<String, String>,
) -> BTreeMap<String, Vec<StackRule>> {
    let mut sizes: Vec<u32> = so.sizes.iter().copied().filter(|n| *n >= 2).collect();
    sizes.sort();
    sizes.dedup();
    // Tier group -> (item, ladder position it sits at now). Items outside every
    // tier group (None) sit where one of them is worth on their style group's ladder.
    let mut items: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    for (name, ns_ty) in stackable {
        let member = desired.iter().find_map(|(ty, tiers)| {
            tiers.iter().find(|(_, ns)| ns.contains(name)).and_then(|(t, _)| ladder_index(t).map(|i| (ty.clone(), i)))
        });
        let (group, i) = match member {
            Some(m) => m,
            None => match so.styles.get(ns_ty) {
                Some(g) if desired.contains_key(g) => (g.clone(), usize::MAX),
                _ => continue,
            },
        };
        items.entry(group).or_default().push((name.clone(), i));
    }
    let mut out = BTreeMap::new();
    for (ty, list) in items {
        let (Some(tiers), Some(thr)) = (desired.get(&ty), so.thresholds.get(&ty)) else { continue };
        // native tier name at each ladder position
        let native = |j: usize| tiers.keys().find(|t| ladder_index(t) == Some(j));
        let mut grouped: BTreeMap<(usize, std::cmp::Reverse<u32>), BTreeSet<String>> = BTreeMap::new();
        for (name, i) in list {
            let Some(p) = prices.get(&name) else { continue };
            if p.div <= 0.0 || p.volume < so.min_volume {
                continue;
            }
            let i = if i == usize::MAX {
                (0..LADDER.len())
                    .find(|&j| native(j).is_some() && thr.get(LADDER[j]).is_some_and(|m| *m > 0.0 && p.div >= *m))
                    .unwrap_or(LADDER.len())
            } else {
                i
            };
            let cap = so.limits.get(&name).copied().unwrap_or(u32::MAX);
            let mut best = u32::MAX;
            for j in 0..i.min(STACK_TOP_TIERS) {
                let (Some(_), Some(min)) = (native(j), thr.get(LADDER[j])) else { continue };
                if *min <= 0.0 {
                    continue;
                }
                if let Some(&n) = sizes.iter().filter(|n| **n <= cap).find(|n| **n as f64 * p.div >= *min) {
                    if n < best {
                        grouped.entry((j, std::cmp::Reverse(n))).or_default().insert(name.clone());
                        best = n;
                    }
                }
            }
        }
        let rules: Vec<StackRule> = grouped
            .into_iter()
            .map(|((j, n), names)| StackRule {
                ty: ty.clone(),
                tier: native(j).unwrap().clone(),
                size: n.0,
                names: names.into_iter().collect(),
            })
            .collect();
        if !rules.is_empty() {
            out.insert(ty, rules);
        }
    }
    out
}

/// A stack rule block styled like `template` (the target tier's own block).
fn stack_block(template: &Block, rule: &StackRule) -> Option<Block> {
    let mut b = template.clone();
    if b.is_commented() {
        b.set_commented(false);
    }
    if b.kind() != "Show" {
        return None;
    }
    b.lines[0] = format!("Show {PFS_STACK} {}/{} {}+", rule.ty, rule.tier, rule.size);
    b.tag = None;
    b.lines.retain(|l| !l.trim_start().starts_with("StackSize"));
    b.set_base_types(&rule.names);
    let indent: String = b.lines.get(1).map(|l| l.chars().take_while(|c| c.is_whitespace()).collect()).unwrap_or_else(|| "\t".into());
    b.lines.insert(1, format!("{indent}StackSize >= {}", rule.size));
    Some(b)
}

fn fmt_price(div: f64, ex_per_div: f64) -> String {
    if div >= 1.0 || ex_per_div <= 0.0 {
        format!("{div:.2}d")
    } else {
        let ex = div * ex_per_div;
        if ex >= 10.0 { format!("{ex:.0}ex") } else { format!("{ex:.1}ex") }
    }
}

/// Move BaseType names between the ladder blocks of managed types.
/// Names in the base that the assignment doesn't know keep their base tier.
pub fn apply(base: &FilterDoc, a: &Assignment, opts: &RenderOptions) -> FilterDoc {
    let mut doc = base.clone();
    doc.strip_pfs_lines();

    // desired: type -> tier -> names
    let mut desired: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for b in doc.blocks() {
        let Some(tag) = &b.tag else { continue };
        if !a.tiers.contains_key(&tag.ty) || ladder_index(&tag.tier).is_none() {
            continue;
        }
        let assigned = &a.tiers[&tag.ty];
        let entry = desired.entry(tag.ty.clone()).or_default();
        entry.entry(tag.tier.clone()).or_default();
        for n in b.base_types().unwrap_or_default() {
            if !assigned.contains_key(&n) {
                entry.entry(tag.tier.clone()).or_default().insert(n);
            }
        }
    }
    // Names the base deliberately keeps in a non-ladder tier of the same group
    // (e.g. `exhide` in a FilterBlade export) stay there and are not re-tiered.
    // (NeverSink sometimes lists a name in both; then the earlier ladder block wins and it isn't held.)
    let mut held: BTreeSet<(String, String)> = BTreeSet::new();
    let mut in_ladder: BTreeSet<(String, String)> = BTreeSet::new();
    for b in doc.blocks() {
        let Some(tag) = &b.tag else { continue };
        if !a.tiers.contains_key(&tag.ty) {
            continue;
        }
        let set = if ladder_index(&tag.tier).is_none() { &mut held } else { &mut in_ladder };
        for n in b.base_types().unwrap_or_default() {
            set.insert((tag.ty.clone(), n));
        }
    }
    held.retain(|k| !in_ladder.contains(k));
    // The base may be newer than the NeverSink release the tiers come from. A name it
    // doesn't have was probably renamed or removed, and PoE2 rejects the whole filter
    // over an unknown name, so it's only added if poe.ninja lists it.
    let known = doc.all_base_type_names();
    for (ty, names) in &a.tiers {
        let Some(tiers) = desired.get_mut(ty) else { continue };
        for (name, tier) in names {
            if held.contains(&(ty.clone(), name.clone())) {
                continue;
            }
            let priced = match opts.group_prices.get(ty) {
                Some(m) => m.contains_key(name),
                None => opts.prices.contains_key(name),
            };
            if !priced && !known.contains(name) {
                continue;
            }
            if let Some(set) = tiers.get_mut(tier) {
                set.insert(name.clone());
            }
        }
    }

    let mut stacks = match &opts.stacks {
        Some(so) => stack_rules(&desired, opts.prices, so, &stack_dropping(&doc, so.styles)),
        None => BTreeMap::new(),
    };
    // Each group's stack rules go before whichever comes first: the group's first
    // ladder block, or any block naming one of their items (NeverSink's own stack
    // blocks for splinters sit elsewhere, and the first matching block wins).
    let mut anchors: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (ty, rules) in &stacks {
        let names: BTreeSet<&String> = rules.iter().flat_map(|r| r.names.iter()).collect();
        let at = doc.blocks().position(|b| {
            let ladder = b.tag.as_ref().is_some_and(|t| &t.ty == ty && ladder_index(&t.tier).is_some());
            ladder || (!b.is_commented() && b.base_types().unwrap_or_default().iter().any(|n| names.contains(n)))
        });
        if let Some(at) = at {
            anchors.entry(at).or_default().push(ty.clone());
        }
    }
    // Style templates: the first block of each ladder tier.
    let mut templates: BTreeMap<(String, String), Block> = BTreeMap::new();
    for b in doc.blocks() {
        if let Some(t) = &b.tag {
            if stacks.contains_key(&t.ty) {
                templates.entry((t.ty.clone(), t.tier.clone())).or_insert_with(|| b.clone());
            }
        }
    }

    let mut new_segments = Vec::with_capacity(doc.segments.len() + 64);
    let mut block_no = 0usize;
    for seg in doc.segments.drain(..) {
        match seg {
            Segment::Block(mut b) => {
                let here = anchors.remove(&block_no).unwrap_or_default();
                block_no += 1;
                for ty in here {
                    if let Some(rules) = stacks.remove(&ty) {
                        for r in &rules {
                            let Some(t) = templates.get(&(r.ty.clone(), r.tier.clone())) else { continue };
                            if let Some(sb) = stack_block(t, r) {
                                new_segments.push(Segment::Block(sb));
                                new_segments.push(Segment::Line(String::new()));
                            }
                        }
                    }
                }
                let target = b
                    .tag
                    .as_ref()
                    .and_then(|t| desired.get(&t.ty).and_then(|m| m.get(&t.tier)).map(|s| (t.clone(), s)));
                if let Some((tag, names)) = target {
                    let names: Vec<String> = names.iter().cloned().collect();
                    let current = b.base_types().unwrap_or_default();
                    if current != names {
                        b.set_base_types(&names);
                    }
                    if opts.price_comments && !names.is_empty() {
                        let priced: Vec<String> = names
                            .iter()
                            .filter_map(|n| {
                                let p = match opts.group_prices.get(&tag.ty) {
                                    Some(m) => m.get(n),
                                    None => opts.prices.get(n),
                                }?;
                                Some(format!("{n}={}", fmt_price(p.div, opts.ex_per_div)))
                            })
                            .collect();
                        if !priced.is_empty() {
                            new_segments.push(Segment::Line(format!("{PFS_MARK} {}/{}: {}", tag.ty, tag.tier, priced.join(", "))));
                        }
                    }
                }
                new_segments.push(Segment::Block(b));
            }
            other => new_segments.push(other),
        }
    }
    doc.segments = new_segments;
    let mut head: Vec<Segment> = opts.stamp.iter().map(|l| Segment::Line(format!("{PFS_MARK} {l}"))).collect();
    if let Some(f) = &opts.import {
        head.push(Segment::Line(format!("{PFS_IMPORT} your own rules, ahead of everything else: edit {f} in this folder")));
        head.push(Segment::Line(import_line(f)));
    }
    if !head.is_empty() {
        head.append(&mut doc.segments);
        doc.segments = head;
    }
    doc
}

/// The player's rules must be imported exactly once, ahead of every rule
/// (the first matching block wins), and nowhere else.
pub fn check_import(out: &FilterDoc, file: Option<&str>) -> Result<()> {
    let imports: Vec<usize> = out
        .segments
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s, Segment::Line(l) if l.starts_with("Import ")))
        .map(|(i, _)| i)
        .collect();
    let Some(file) = file else { return Ok(()) };
    let want = import_line(file);
    let first_block = out.segments.iter().position(|s| matches!(s, Segment::Block(_))).unwrap_or(usize::MAX);
    let ours: Vec<usize> = imports.iter().copied().filter(|&i| matches!(&out.segments[i], Segment::Line(l) if *l == want)).collect();
    if ours.len() != 1 || ours[0] > first_block {
        bail!("the import of {file} must appear once, before the first rule");
    }
    Ok(())
}

/// Sanity checks before a generated filter may replace a live one.
pub fn validate(base: &FilterDoc, out: &FilterDoc, managed: &[String]) -> Result<()> {
    let mut errors = Vec::new();
    let bc = base.blocks().filter(|b| !b.is_pfs_stack()).count();
    let oc = out.blocks().filter(|b| !b.is_pfs_stack()).count();
    let stack_blocks: Vec<&Block> = out.blocks().filter(|b| b.is_pfs_stack()).collect();
    if stack_blocks.len() > 300 {
        errors.push(format!("{} stack rules (limit 300)", stack_blocks.len()));
    }
    for b in &stack_blocks {
        let ok = b.kind() == "Show"
            && !b.is_commented()
            && b.lines.iter().any(|l| l.trim_start().starts_with("StackSize >="))
            && matches!(b.base_types(), Some(v) if !v.is_empty());
        if !ok {
            errors.push(format!("malformed stack rule: {}", b.lines[0]));
        }
    }
    if bc != oc {
        errors.push(format!("block count changed {bc} -> {oc}"));
    }
    let tags = |d: &FilterDoc| d.blocks().filter_map(|b| b.tag.clone()).collect::<BTreeSet<_>>();
    if tags(base) != tags(out) {
        errors.push("set of $type/$tier tags changed".into());
    }
    let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
    for b in out.blocks() {
        let Some(tag) = &b.tag else { continue };
        if !managed.contains(&tag.ty) || ladder_index(&tag.tier).is_none() {
            continue;
        }
        let names = b.base_types();
        if !b.is_commented() && matches!(&names, Some(v) if v.is_empty()) {
            errors.push(format!("active block {}/{} has an empty BaseType", tag.ty, tag.tier));
        }
        for n in names.unwrap_or_default() {
            if let Some(prev) = seen.insert((tag.ty.clone(), n.clone()), tag.tier.clone()) {
                errors.push(format!("{n} is in both {}/{prev} and {}/{}", tag.ty, tag.ty, tag.tier));
            }
        }
    }
    let size = |d: &FilterDoc| {
        d.segments
            .iter()
            .flat_map(|s| match s {
                Segment::Line(l) if !l.starts_with(PFS_MARK) => vec![l],
                Segment::Block(b) if !b.is_pfs_stack() => b.lines.iter().collect(),
                _ => vec![],
            })
            .map(|l| l.len() + 1)
            .sum::<usize>() as f64
    };
    let (bl, ol) = (size(base), size(out));
    if bl > 0.0 && ((ol - bl) / bl).abs() > 0.10 {
        errors.push(format!("size changed by {:.0}%", (ol - bl) / bl * 100.0));
    }
    if !errors.is_empty() {
        bail!("generated filter failed validation: {}", errors.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_the_base_dropped_are_only_added_back_with_a_price() {
        let base = FilterDoc::parse("Show # $type->currency $tier->a\n\tBaseType == \"Orb A\"\n");
        let mut a = Assignment::default();
        a.tiers.insert(
            "currency".into(),
            ["Orb A", "Renamed Orb", "New Orb"].iter().map(|n| (n.to_string(), "a".to_string())).collect(),
        );
        let prices: HashMap<String, Price> =
            [("New Orb".to_string(), Price { div: 1.0, volume: 10.0, category: "Currency".into(), listings: None, source: None, icon: None })].into();
        let groups = BTreeMap::new();
        let out = apply(&base, &a, &RenderOptions { prices: &prices, group_prices: &groups, ex_per_div: 0.0, price_comments: false, stamp: vec![], stacks: None, import: None });
        let names = out.blocks().next().unwrap().base_types().unwrap();
        assert_eq!(names, vec!["New Orb".to_string(), "Orb A".to_string()]);
    }

    #[test]
    fn items_hidden_by_the_base_stay_hidden() {
        let base = FilterDoc::parse(concat!(
            "Show # $type->currency $tier->a\n\tBaseType == \"Orb A\"\n\n",
            "Show # $type->currency $tier->b\n\tBaseType == \"Orb B\"\n\n",
            "Hide # $type->currency $tier->exhide\n\tBaseType == \"Orb X\"\n",
        ));
        let mut a = Assignment::default();
        a.tiers.insert(
            "currency".into(),
            [("Orb A", "b"), ("Orb B", "a"), ("Orb X", "a")].iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
        );
        let prices = HashMap::new();
        let groups = BTreeMap::new();
        let out = apply(&base, &a, &RenderOptions { prices: &prices, group_prices: &groups, ex_per_div: 0.0, price_comments: false, stamp: vec![], stacks: None, import: None });
        let tiers: Vec<(String, Vec<String>)> =
            out.blocks().map(|b| (b.tag.clone().unwrap().tier, b.base_types().unwrap())).collect();
        assert_eq!(tiers[0], ("a".into(), vec!["Orb B".to_string()]));
        assert_eq!(tiers[1], ("b".into(), vec!["Orb A".to_string()]));
        assert_eq!(tiers[2], ("exhide".into(), vec!["Orb X".to_string()]));
    }

    #[test]
    fn stacks_of_cheap_items_get_higher_tier_rules() {
        let base = FilterDoc::parse(concat!(
            // NeverSink's own splinter stack block comes first in the file.
            "Show # $type->currency->splinter $tier->t1
	StackSize >= 20
	BaseType == \"Cheap Splinter\" \"Thin Splinter\"
	SetFontSize 40

",
            "Show # $type->fragments->generic $tier->s
	BaseType == \"Big Frag\"
	SetFontSize 45

",
            "Show # $type->fragments->generic $tier->a
	BaseType == \"Mid Frag\"
	SetFontSize 42

",
            "Show # $type->fragments->generic $tier->c
	BaseType == \"Small Frag\"
	SetFontSize 35
",
        ));
        let mut a = Assignment::default();
        a.tiers.insert(
            "fragments->generic".into(),
            [("Big Frag", "s"), ("Mid Frag", "a"), ("Small Frag", "c")].iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
        );
        let p = |div: f64, volume: f64| Price { div, volume, category: "Fragments".into(), listings: None, source: None, icon: None };
        let prices: HashMap<String, Price> = [
            ("Big Frag".to_string(), p(2.0, 50.0)),
            ("Mid Frag".to_string(), p(0.2, 50.0)),
            ("Small Frag".to_string(), p(0.03, 50.0)), // drops one at a time: no stack rules
            ("Cheap Splinter".to_string(), p(0.03, 50.0)),
            ("Thin Splinter".to_string(), p(0.03, 0.1)), // too little volume: no stack rules
        ]
        .into();
        // Cheap Splinter only stacks to 10 here, so its 20+ rule for S is impossible and dropped.
        let limits: BTreeMap<String, u32> = [("Cheap Splinter".to_string(), 10)].into();
        let thr: BTreeMap<String, BTreeMap<String, f64>> = [(
            "fragments->generic".to_string(),
            [("s", 0.5), ("a", 0.1), ("b", 0.02), ("c", 0.005)].iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        )]
        .into();
        let styles: BTreeMap<String, String> = [("currency->splinter".to_string(), "fragments->generic".to_string())].into();
        let types = vec!["fragments->generic".to_string()];
        let groups = BTreeMap::new();
        let opts = RenderOptions {
            prices: &prices,
            group_prices: &groups,
            ex_per_div: 0.0,
            price_comments: false,
            stamp: vec![],
            stacks: Some(StackOptions { styles: &styles, sizes: &[3, 5, 10, 20], thresholds: &thr, min_volume: 1.0, limits: &limits }),
            import: Some("PFS_custom.filter".into()),
        };
        let out = apply(&base, &a, &opts);
        validate(&base, &out, &types).unwrap();
        check_import(&out, Some("PFS_custom.filter")).unwrap();
        assert!(check_import(&out, Some("Other.filter")).is_err());
        assert!(out.render().starts_with("# pfs-import your own rules"));
        let rules: Vec<(String, Vec<String>)> = out
            .blocks()
            .filter(|b| b.is_pfs_stack())
            .map(|b| (b.lines[..2].join("|"), b.base_types().unwrap()))
            .collect();
        // 5 x 0.03 = 0.15 reaches A. Small Frag gets nothing: it doesn't drop in stacks.
        assert_eq!(rules, vec![("Show # pfs-stack fragments->generic/a 5+|\tStackSize >= 5".to_string(), vec!["Cheap Splinter".to_string()])]);
        // The rule comes right after the import, before NeverSink's splinter block
        // (first match wins), and copies tier A's style.
        let first = out.blocks().next().unwrap();
        assert!(first.is_pfs_stack());
        assert!(first.lines.iter().any(|l| l == "\tSetFontSize 42"));
        // Re-rendering from our own output drops the old stack rules first.
        let again = apply(&FilterDoc::parse(&out.render()), &a, &opts);
        assert_eq!(again.render(), out.render());
    }

}
