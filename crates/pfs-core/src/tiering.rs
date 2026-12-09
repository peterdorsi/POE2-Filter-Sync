//! Price -> tier assignment with volume floor, hysteresis, step cap,
//! S/A protection, league-start mode and pins.

use crate::parse::FilterDoc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const LADDER: [&str; 6] = ["s", "a", "b", "c", "d", "e"];

pub fn ladder_index(t: &str) -> Option<usize> {
    LADDER.iter().position(|x| *x == t)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Price {
    /// Value in divine orbs.
    pub div: f64,
    /// Trade volume, in divines traded (poe.ninja `volumePrimaryValue`).
    pub volume: f64,
    pub category: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemState {
    pub tier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<(String, u32)>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TierState {
    pub league: Option<String>,
    pub league_seen_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Keyed by "type|name".
    pub items: BTreeMap<String, ItemState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Move {
    pub ty: String,
    pub name: String,
    pub from: String,
    pub to: String,
    pub div: Option<f64>,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct TierParams {
    pub thresholds: BTreeMap<String, BTreeMap<String, f64>>, // type -> tier -> min div
    pub min_volume: f64,
    pub margin: f64,
    pub runs: u32,
    pub max_step: usize,
    /// How many tiers below NeverSink's own tier an item may fall.
    pub max_below_upstream: usize,
    pub league_start: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Assignment {
    /// type -> name -> tier
    pub tiers: BTreeMap<String, BTreeMap<String, String>>,
    pub moves: Vec<Move>,
    pub state: BTreeMap<String, ItemState>,
    /// type -> ordered ladder tiers present in the reference filter
    pub ladders: BTreeMap<String, Vec<String>>,
}

/// Collect, for each managed type, the ladder tiers present and the names in them.
pub fn ladder_membership(
    doc: &FilterDoc,
    managed: &[String],
) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, BTreeMap<String, String>>) {
    let mut ladders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut members: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for b in doc.blocks() {
        let Some(tag) = &b.tag else { continue };
        if !managed.contains(&tag.ty) || ladder_index(&tag.tier).is_none() {
            continue;
        }
        let l = ladders.entry(tag.ty.clone()).or_default();
        if !l.contains(&tag.tier) {
            l.push(tag.tier.clone());
        }
        let m = members.entry(tag.ty.clone()).or_default();
        for n in b.base_types().unwrap_or_default() {
            m.entry(n).or_insert_with(|| tag.tier.clone());
        }
    }
    for l in ladders.values_mut() {
        l.sort_by_key(|t| ladder_index(t));
    }
    (ladders, members)
}

fn tier_for(div: f64, thr: &BTreeMap<String, f64>) -> &'static str {
    for t in &LADDER[..5] {
        if let Some(min) = thr.get(*t) {
            if div >= *min {
                return t;
            }
        }
    }
    "e"
}

/// Nearest tier present in `ladder`, preferring worse tiers, then better ones.
fn clamp(t: &str, ladder: &[String]) -> String {
    if ladder.iter().any(|x| x == t) {
        return t.to_string();
    }
    let i = ladder_index(t).unwrap_or(5);
    for j in i + 1..LADDER.len() {
        if ladder.iter().any(|x| x == LADDER[j]) {
            return LADDER[j].to_string();
        }
    }
    for j in (0..i).rev() {
        if ladder.iter().any(|x| x == LADDER[j]) {
            return LADDER[j].to_string();
        }
    }
    t.to_string()
}

fn strong_move(div: f64, prev: usize, target: usize, thr: &BTreeMap<String, f64>, margin: f64) -> bool {
    let th = |i: usize| thr.get(LADDER[i]).copied().unwrap_or(0.0);
    if target < prev {
        // moving up: must clear the bar of the tier just above prev by the margin
        div >= th(prev - 1) * (1.0 + margin)
    } else {
        // moving down: must be below prev's own bar by the margin
        prev < 5 && div <= th(prev) * (1.0 - margin)
    }
}

pub struct TierInput<'a> {
    pub reference: &'a FilterDoc,
    pub managed: &'a [String],
    pub prices: &'a HashMap<String, Price>,
    pub pins: &'a BTreeMap<String, String>,
    pub adopt: &'a BTreeMap<String, String>,
    pub prev: &'a BTreeMap<String, ItemState>,
    pub params: &'a TierParams,
}

pub fn assign(input: &TierInput) -> Assignment {
    let p = input.params;
    let (ladders, mut members) = ladder_membership(input.reference, input.managed);
    let known: HashSet<String> = input.reference.all_base_type_names();

    // Adopt brand-new items into their category's group (upstream tier = none).
    let mut adopted: HashSet<(String, String)> = HashSet::new();
    for (name, price) in input.prices {
        if known.contains(name) {
            continue;
        }
        if let Some(ty) = input.adopt.get(&price.category) {
            if ladders.contains_key(ty) && price.volume >= p.min_volume {
                members.entry(ty.clone()).or_default().insert(name.clone(), String::new());
                adopted.insert((ty.clone(), name.clone()));
            }
        }
    }

    let mut out = Assignment { ladders: ladders.clone(), ..Default::default() };
    for (ty, names) in &members {
        let ladder = &ladders[ty];
        let empty = BTreeMap::new();
        let thr = p.thresholds.get(ty).unwrap_or(&empty);
        for (name, upstream) in names {
            let key = format!("{ty}|{name}");
            let price = input.prices.get(name);
            let is_new = adopted.contains(&(ty.clone(), name.clone()));
            let prev_state = input.prev.get(&key);
            let prev = match prev_state {
                Some(s) if ladder.contains(&s.tier) => s.tier.clone(),
                _ if is_new => clamp(tier_for(price.map(|x| x.div).unwrap_or(0.0), thr), ladder),
                _ => upstream.clone(),
            };
            let (final_tier, pending, reason) = decide(name, &prev, upstream, price, ladder, thr, input.pins, prev_state, p);
            if final_tier != prev || (is_new && prev_state.is_none()) {
                out.moves.push(Move {
                    ty: ty.clone(),
                    name: name.clone(),
                    from: if is_new && prev_state.is_none() { "new".into() } else { prev.clone() },
                    to: final_tier.clone(),
                    div: price.map(|x| x.div),
                    reason: reason.to_string(),
                });
            }
            out.state.insert(key, ItemState { tier: final_tier.clone(), pending });
            out.tiers.entry(ty.clone()).or_default().insert(name.clone(), final_tier);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn decide(
    name: &str,
    prev: &str,
    upstream: &str,
    price: Option<&Price>,
    ladder: &[String],
    thr: &BTreeMap<String, f64>,
    pins: &BTreeMap<String, String>,
    prev_state: Option<&ItemState>,
    p: &TierParams,
) -> (String, Option<(String, u32)>, &'static str) {
    if let Some(pin) = pins.get(name) {
        if ladder.contains(pin) {
            return (pin.clone(), None, "pin");
        }
    }
    let Some(price) = price else { return (prev.to_string(), None, "no price") };
    if price.volume < p.min_volume {
        return (prev.to_string(), None, "low volume");
    }
    let prev_i = ladder_index(prev).unwrap_or(5);
    let mut target = clamp(tier_for(price.div, thr), ladder);
    let mut ti = ladder_index(&target).unwrap_or(5);

    if p.league_start && ti > prev_i {
        return (prev.to_string(), None, "league start");
    }
    // Never let an item NeverSink rates S/A fall below C automatically.
    if matches!(upstream, "s" | "a") && ti > 3 {
        target = clamp("c", ladder);
        ti = ladder_index(&target).unwrap_or(3);
    }
    if let Some(ui) = ladder_index(upstream) {
        if ti > ui + p.max_below_upstream {
            target = clamp(LADDER[(ui + p.max_below_upstream).min(5)], ladder);
            ti = ladder_index(&target).unwrap_or(5);
        }
    }
    if ti.abs_diff(prev_i) > p.max_step {
        let capped = if ti > prev_i { prev_i + p.max_step } else { prev_i - p.max_step };
        target = clamp(LADDER[capped.min(5)], ladder);
        ti = ladder_index(&target).unwrap_or(5);
    }
    if ti == prev_i {
        return (prev.to_string(), None, "steady");
    }
    if strong_move(price.div, prev_i, ti, thr, p.margin) {
        return (target, None, "price");
    }
    let count = match prev_state.and_then(|s| s.pending.as_ref()) {
        Some((t, c)) if *t == target => c + 1,
        _ => 1,
    };
    if count >= p.runs {
        (target, None, "price (sustained)")
    } else {
        (prev.to_string(), Some((target, count)), "pending")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> FilterDoc {
        FilterDoc::parse(concat!(
            "Show # $type->currency $tier->s\n\tBaseType == \"Divine Orb\"\n\n",
            "Show # $type->currency $tier->a\n\tBaseType == \"Orb of Chance\"\n\n",
            "Show # $type->currency $tier->b\n\tBaseType == \"Regal Orb\" \"Vaal Orb\"\n\n",
            "Show # $type->currency $tier->c\n\tBaseType == \"Exalted Orb\"\n\n",
            "Show # $type->currency $tier->d\n\tBaseType == \"Chance Shard\"\n\n",
            "#Show # $type->currency $tier->e\n#\tSetFontSize 30\n\n",
            "Hide # $type->currency $tier->exhide\n\tBaseType == \"Scroll of Wisdom\"\n",
        ))
    }

    fn params() -> TierParams {
        let t: BTreeMap<String, f64> =
            [("s", 0.5), ("a", 0.1), ("b", 0.02), ("c", 0.005), ("d", 0.001)].iter().map(|(k, v)| (k.to_string(), *v)).collect();
        TierParams {
            thresholds: [("currency".to_string(), t)].into(),
            min_volume: 1.0,
            margin: 0.15,
            runs: 2,
            max_step: 2,
            max_below_upstream: 5,
            league_start: false,
        }
    }

    fn price(div: f64) -> Price {
        Price { div, volume: 10.0, category: "Currency".into() }
    }

    fn run(prices: &[(&str, f64)], pins: &[(&str, &str)], prev: &BTreeMap<String, ItemState>, p: &TierParams) -> Assignment {
        let d = doc();
        let managed = vec!["currency".to_string()];
        let prices: HashMap<String, Price> = prices.iter().map(|(n, v)| (n.to_string(), price(*v))).collect();
        let pins: BTreeMap<String, String> = pins.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let adopt = BTreeMap::new();
        assign(&TierInput { reference: &d, managed: &managed, prices: &prices, pins: &pins, adopt: &adopt, prev, params: p })
    }

    #[test]
    fn ladder_excludes_special_tiers() {
        let (ladders, members) = ladder_membership(&doc(), &["currency".to_string()]);
        assert_eq!(ladders["currency"], vec!["s", "a", "b", "c", "d", "e"]);
        assert!(!members["currency"].contains_key("Scroll of Wisdom"));
    }

    #[test]
    fn strong_price_moves_immediately_weak_waits() {
        let prev = BTreeMap::new();
        // Regal (b) worth 0.2 div -> a; 0.2 >= 0.1*1.15 -> strong
        let a = run(&[("Regal Orb", 0.2)], &[], &prev, &params());
        assert_eq!(a.tiers["currency"]["Regal Orb"], "a");
        // Vaal (b) worth 0.105 div -> a, but within margin -> pending
        let a1 = run(&[("Vaal Orb", 0.105)], &[], &prev, &params());
        assert_eq!(a1.tiers["currency"]["Vaal Orb"], "b");
        assert_eq!(a1.state["currency|Vaal Orb"].pending, Some(("a".into(), 1)));
        // second run with same price -> moves
        let a2 = run(&[("Vaal Orb", 0.105)], &[], &a1.state, &params());
        assert_eq!(a2.tiers["currency"]["Vaal Orb"], "a");
    }

    #[test]
    fn step_cap_protection_pins_and_volume() {
        let prev = BTreeMap::new();
        // Chance Shard (d) worth 10 div -> would be s, capped to b (2 steps)
        let a = run(&[("Chance Shard", 10.0), ("Divine Orb", 0.0001), ("Exalted Orb", 1.0)], &[("Exalted Orb", "d")], &prev, &params());
        assert_eq!(a.tiers["currency"]["Chance Shard"], "b");
        // Divine (s) crashing -> protected at c, and step cap (s->b max) -> b
        assert_eq!(a.tiers["currency"]["Divine Orb"], "b");
        assert_eq!(a.tiers["currency"]["Exalted Orb"], "d");
        // low volume keeps tier
        let d = doc();
        let mut prices = HashMap::new();
        prices.insert("Regal Orb".to_string(), Price { div: 5.0, volume: 0.1, category: "Currency".into() });
        let managed = vec!["currency".to_string()];
        let empty = BTreeMap::new();
        let r = assign(&TierInput { reference: &d, managed: &managed, prices: &prices, pins: &empty, adopt: &empty, prev: &prev, params: &params() });
        assert_eq!(r.tiers["currency"]["Regal Orb"], "b");
    }

    #[test]
    fn league_start_only_moves_up() {
        let mut p = params();
        p.league_start = true;
        let a = run(&[("Orb of Chance", 0.0001), ("Regal Orb", 1.0)], &[], &BTreeMap::new(), &p);
        assert_eq!(a.tiers["currency"]["Orb of Chance"], "a");
        assert_eq!(a.tiers["currency"]["Regal Orb"], "s");
    }

    #[test]
    fn floor_below_upstream() {
        let mut p = params();
        p.max_below_upstream = 1;
        // Exalted (c) nearly worthless -> at most d
        let a = run(&[("Exalted Orb", 0.000001)], &[], &BTreeMap::new(), &p);
        assert_eq!(a.tiers["currency"]["Exalted Orb"], "d");
    }
}
