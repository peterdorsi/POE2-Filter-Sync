//! Apply a tier assignment to a base filter, annotate and validate it.

use crate::parse::{Block, FilterDoc, Segment, PFS_MARK, PFS_STACK};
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
}

pub struct StackOptions<'a> {
    /// Tier groups that get stack rules (stackable currency).
    pub types: &'a [String],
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
fn stack_rules(
    desired: &BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    prices: &HashMap<String, Price>,
    so: &StackOptions,
) -> BTreeMap<String, Vec<StackRule>> {
    let mut sizes: Vec<u32> = so.sizes.iter().copied().filter(|n| *n >= 2).collect();
    sizes.sort();
    sizes.dedup();
    let mut out = BTreeMap::new();
    for ty in so.types {
        let (Some(tiers), Some(thr)) = (desired.get(ty), so.thresholds.get(ty)) else { continue };
        // native tier name at each ladder position
        let native = |j: usize| tiers.keys().find(|t| ladder_index(t) == Some(j));
        let mut grouped: BTreeMap<(usize, std::cmp::Reverse<u32>), BTreeSet<String>> = BTreeMap::new();
        for (tier, names) in tiers {
            let Some(i) = ladder_index(tier) else { continue };
            for name in names {
                let Some(p) = prices.get(name) else { continue };
                if p.div <= 0.0 || p.volume < so.min_volume {
                    continue;
                }
                let cap = so.limits.get(name).copied().unwrap_or(u32::MAX);
                let mut best = u32::MAX;
                for j in 0..i {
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
            out.insert(ty.clone(), rules);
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
    for (ty, names) in &a.tiers {
        let Some(tiers) = desired.get_mut(ty) else { continue };
        for (name, tier) in names {
            if held.contains(&(ty.clone(), name.clone())) {
                continue;
            }
            if let Some(set) = tiers.get_mut(tier) {
                set.insert(name.clone());
            }
        }
    }

    let mut stacks = match &opts.stacks {
        Some(so) => stack_rules(&desired, opts.prices, so),
        None => BTreeMap::new(),
    };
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
    for seg in doc.segments.drain(..) {
        match seg {
            Segment::Block(mut b) => {
                // Stack rules go right before the group's first ladder block.
                if let Some(tag) = b.tag.clone().filter(|t| ladder_index(&t.tier).is_some()) {
                    if let Some(rules) = stacks.remove(&tag.ty) {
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
    if !opts.stamp.is_empty() {
        let mut head: Vec<Segment> = opts.stamp.iter().map(|l| Segment::Line(format!("{PFS_MARK} {l}"))).collect();
        head.append(&mut doc.segments);
        doc.segments = head;
    }
    doc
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
        let out = apply(&base, &a, &RenderOptions { prices: &prices, group_prices: &groups, ex_per_div: 0.0, price_comments: false, stamp: vec![], stacks: None });
        let tiers: Vec<(String, Vec<String>)> =
            out.blocks().map(|b| (b.tag.clone().unwrap().tier, b.base_types().unwrap())).collect();
        assert_eq!(tiers[0], ("a".into(), vec!["Orb B".to_string()]));
        assert_eq!(tiers[1], ("b".into(), vec!["Orb A".to_string()]));
        assert_eq!(tiers[2], ("exhide".into(), vec!["Orb X".to_string()]));
    }

    #[test]
    fn stacks_of_cheap_items_get_higher_tier_rules() {
        let base = FilterDoc::parse(concat!(
            "Show # $type->currency $tier->s
	Class == \"Stackable Currency\"
	BaseType == \"Big Orb\"
	SetFontSize 45

",
            "Show # $type->currency $tier->a
	Class == \"Stackable Currency\"
	BaseType == \"Mid Orb\"
	SetFontSize 42

",
            "Show # $type->currency $tier->c
	Class == \"Stackable Currency\"
	BaseType == \"Small Orb\" \"Thin Orb\"
	SetFontSize 35
",
        ));
        let mut a = Assignment::default();
        a.tiers.insert(
            "currency".into(),
            [("Big Orb", "s"), ("Mid Orb", "a"), ("Small Orb", "c"), ("Thin Orb", "c")]
                .iter()
                .map(|(n, t)| (n.to_string(), t.to_string()))
                .collect(),
        );
        let p = |div: f64, volume: f64| Price { div, volume, category: "Currency".into(), listings: None, source: None, icon: None };
        let prices: HashMap<String, Price> = [
            ("Big Orb".to_string(), p(2.0, 50.0)),
            ("Mid Orb".to_string(), p(0.2, 50.0)),
            ("Small Orb".to_string(), p(0.03, 50.0)),
            ("Thin Orb".to_string(), p(0.03, 0.1)), // too little volume: no stack rules
        ]
        .into();
        // Small Orb only stacks to 10, so its 20+ rule for S is impossible and dropped.
        let limits: BTreeMap<String, u32> = [("Small Orb".to_string(), 10), ("Mid Orb".to_string(), 1)].into();
        let thr: BTreeMap<String, BTreeMap<String, f64>> = [(
            "currency".to_string(),
            [("s", 0.5), ("a", 0.1), ("b", 0.02), ("c", 0.005)].iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        )]
        .into();
        let types = vec!["currency".to_string()];
        let groups = BTreeMap::new();
        let opts = RenderOptions {
            prices: &prices,
            group_prices: &groups,
            ex_per_div: 0.0,
            price_comments: false,
            stamp: vec![],
            stacks: Some(StackOptions { types: &types, sizes: &[3, 5, 10, 20], thresholds: &thr, min_volume: 1.0, limits: &limits }),
        };
        let out = apply(&base, &a, &opts);
        validate(&base, &out, &types).unwrap();
        let rules: Vec<(String, Vec<String>)> = out
            .blocks()
            .filter(|b| b.is_pfs_stack())
            .map(|b| (b.lines[..2].join("|"), b.base_types().unwrap()))
            .collect();
        // Small Orb: 20 x 0.03 = 0.6 would reach S, but it stacks to 10; 5 x 0.03 = 0.15 reaches A.
        // Mid Orb (3 x 0.2 = 0.6 would reach S) doesn't stack at all.
        assert_eq!(rules, vec![("Show # pfs-stack currency/a 5+|	StackSize >= 5".to_string(), vec!["Small Orb".to_string()])]);
        // Stack rules come first and copy the target tier's style.
        let first = out.blocks().next().unwrap();
        assert!(first.is_pfs_stack());
        assert!(first.lines.iter().any(|l| l == "	SetFontSize 42"));
        // Re-rendering from our own output drops the old stack rules first.
        let again = apply(&FilterDoc::parse(&out.render()), &a, &opts);
        assert_eq!(again.render(), out.render());
    }

}
