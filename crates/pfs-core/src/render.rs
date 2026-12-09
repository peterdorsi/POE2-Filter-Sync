//! Apply a tier assignment to a base filter, annotate and validate it.

use crate::parse::{FilterDoc, Segment, PFS_MARK};
use crate::tiering::{ladder_index, Assignment, Price};
use anyhow::{bail, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub struct RenderOptions<'a> {
    pub prices: &'a HashMap<String, Price>,
    /// Per-group prices (uniques by base type); used instead of `prices` for that group.
    pub group_prices: &'a BTreeMap<String, HashMap<String, Price>>,
    pub ex_per_div: f64,
    pub price_comments: bool,
    pub stamp: Vec<String>,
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

    let mut new_segments = Vec::with_capacity(doc.segments.len() + 64);
    for seg in doc.segments.drain(..) {
        match seg {
            Segment::Block(mut b) => {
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
    let bc = base.blocks().count();
    let oc = out.blocks().count();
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
        d.render().lines().filter(|l| !l.starts_with(PFS_MARK)).map(|l| l.len() + 1).sum::<usize>() as f64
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
        let out = apply(&base, &a, &RenderOptions { prices: &prices, group_prices: &groups, ex_per_div: 0.0, price_comments: false, stamp: vec![] });
        let tiers: Vec<(String, Vec<String>)> =
            out.blocks().map(|b| (b.tag.clone().unwrap().tier, b.base_types().unwrap())).collect();
        assert_eq!(tiers[0], ("a".into(), vec!["Orb B".to_string()]));
        assert_eq!(tiers[1], ("b".into(), vec!["Orb A".to_string()]));
        assert_eq!(tiers[2], ("exhide".into(), vec!["Orb X".to_string()]));
    }
}
