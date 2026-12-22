//! Plain-language summary of one sync, built from its tier moves and the prices
//! before and after. Fixed templates only, so the same sync always reads the same.

use crate::ninja::PriceSnapshot;
use crate::tiering::{ladder_index, Move, Price};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Items named per line before "+N more".
const NAMED: usize = 4;
/// Price changes smaller than this factor are not worth a line.
const MIN_RATIO: f64 = 1.5;
/// Items that stay cheaper than this (in divines) are left out of the price lines.
const MIN_DIV: f64 = 0.5;
/// Price lines need this many times the volume and listings that tiering asks for:
/// thinly traded items swing a lot without meaning much.
const TRADED: f64 = 5.0;
/// A group is only called out once it has this many moves.
const MIN_GROUP: usize = 3;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// e.g. "44 tier changes: 31 up, 13 down"
    pub headline: String,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub label: String,
    pub text: String,
}

/// Prices on both sides of a sync, and what counts as enough trading.
pub struct PriceChange<'a> {
    pub before: &'a PriceSnapshot,
    pub after: &'a PriceSnapshot,
    pub min_volume: f64,
    pub min_listings: u32,
}

#[derive(PartialEq)]
enum Dir {
    New,
    Up,
    Down,
}

fn dir(m: &Move) -> Dir {
    if m.from == "new" {
        Dir::New
    } else if ladder_index(&m.to) < ladder_index(&m.from) {
        Dir::Up
    } else {
        Dir::Down
    }
}

fn top(tier: &str) -> bool {
    ladder_index(tier).is_some_and(|i| i <= 1)
}

/// A move into S or A from a lower tier (or a new item placed there).
pub fn reached_top(m: &Move) -> bool {
    top(&m.to) && !top(&m.from)
}

pub fn build(moves: &[Move], prices: Option<&PriceChange>) -> Summary {
    let mut lines = Vec::new();
    let mut add = |label: String, text: String| {
        if !text.is_empty() {
            lines.push(Line { label, text });
        }
    };

    let by_price = |keep: &dyn Fn(&Move) -> bool| {
        let mut v: Vec<&Move> = moves.iter().filter(|m| keep(m)).collect();
        v.sort_by(|a, b| b.div.unwrap_or(0.0).total_cmp(&a.div.unwrap_or(0.0)).then_with(|| a.name.cmp(&b.name)));
        listed(&v.into_iter().map(named).collect::<Vec<_>>())
    };
    add("Now in the top tiers (S/A)".into(), by_price(&reached_top));
    add("Dropped out of the top tiers".into(), by_price(&|m| top(&m.from) && !top(&m.to)));

    if let Some(p) = prices.filter(|p| p.before.league == p.after.league) {
        let (rises, falls) = price_changes(p);
        let since = span(p.after.fetched_at - p.before.fetched_at);
        add(format!("Biggest price rises in {since}"), rises);
        add(format!("Biggest price falls in {since}"), falls);
    }

    let mut groups: BTreeMap<&str, Vec<&Move>> = BTreeMap::new();
    for m in moves {
        groups.entry(&m.ty).or_default().push(m);
    }
    // Ties go to the first name, so the result doesn't depend on order.
    let busiest = groups.iter().rev().max_by_key(|(_, v)| v.len());
    if let Some((ty, v)) = busiest.filter(|(_, v)| groups.len() > 1 && v.len() >= MIN_GROUP) {
        add("Most active group".into(), format!("{}, {}", group_name(ty), counts(v.iter().copied())));
    }

    let headline = match moves.len() {
        0 => "No tier changes".to_string(),
        1 => format!("1 tier change: {}", counts(moves)),
        n => format!("{n} tier changes: {}", counts(moves)),
    };
    Summary { headline, lines }
}

fn counts<'a>(moves: impl IntoIterator<Item = &'a Move>) -> String {
    let (mut up, mut down, mut new) = (0, 0, 0);
    for m in moves {
        match dir(m) {
            Dir::Up => up += 1,
            Dir::Down => down += 1,
            Dir::New => new += 1,
        }
    }
    let parts: Vec<String> =
        [(up, "up"), (down, "down"), (new, "new")].iter().filter(|(n, _)| *n > 0).map(|(n, w)| format!("{n} {w}")).collect();
    parts.join(", ")
}

fn named(m: &Move) -> String {
    match m.div {
        Some(d) => format!("{} ({} div)", m.name, amount(d)),
        None => m.name.clone(),
    }
}

fn listed(items: &[String]) -> String {
    let shown = items.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
    match items.len().saturating_sub(NAMED) {
        0 => shown,
        more => format!("{shown} (+{more} more)"),
    }
}

/// The largest rises and falls, as text. A change has to be large for the item (`MIN_RATIO`)
/// to count, then the most divines gained or lost come first.
fn price_changes(p: &PriceChange) -> (String, String) {
    let traded = |x: &Price| match x.listings {
        Some(n) => f64::from(n) >= f64::from(p.min_listings) * TRADED,
        None => x.volume >= p.min_volume * TRADED,
    };
    let general = p.after.prices.iter().map(|(n, x)| (n, x, p.before.prices.get(n)));
    let grouped = p.after.group_prices.iter().flat_map(|(ty, m)| {
        let old = p.before.group_prices.get(ty);
        m.iter().map(move |(n, x)| (n, x, old.and_then(|o| o.get(n))))
    });
    let (mut rises, mut falls) = (Vec::new(), Vec::new());
    for (name, new, old) in general.chain(grouped) {
        let Some(old) = old else { continue };
        // A base now priced by a different unique is not the same item getting dearer.
        if old.source != new.source || !traded(old) || !traded(new) || old.div <= 0.0 || new.div <= 0.0 {
            continue;
        }
        if old.div.max(new.div) < MIN_DIV {
            continue;
        }
        let ratio = new.div / old.div;
        let label = new.source.as_deref().unwrap_or(name);
        let text = format!("{label} {} → {} div", amount(old.div), amount(new.div));
        if ratio >= MIN_RATIO {
            rises.push((new.div - old.div, text));
        } else if ratio <= 1.0 / MIN_RATIO {
            falls.push((old.div - new.div, text));
        }
    }
    let ranked = |mut v: Vec<(f64, String)>| {
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        v.into_iter().take(NAMED).map(|(_, t)| t).collect::<Vec<_>>().join(", ")
    };
    (ranked(rises), ranked(falls))
}

fn amount(div: f64) -> String {
    match div {
        d if d >= 99.95 => format!("{d:.0}"),
        d if d >= 0.995 => format!("{d:.1}"),
        d if d >= 0.01 => format!("{d:.2}"),
        d => format!("{d:.4}"),
    }
}

fn span(d: chrono::Duration) -> String {
    let mins = d.num_minutes().max(1);
    if mins < 60 {
        format!("{mins} min")
    } else if mins < 48 * 60 {
        format!("{} h", (mins as f64 / 60.0).round())
    } else {
        format!("{} days", (mins as f64 / 1440.0).round())
    }
}

/// Same names as the app's group column (`GROUPS` in app.js).
fn group_name(ty: &str) -> &str {
    match ty {
        "currency" => "Currency",
        "currency->catalysts" => "Catalysts",
        "currency->emotions" => "Emotions",
        "currency->essence" => "Essences",
        "currency->omen" => "Omens",
        "fragments->generic" => "Fragments",
        "gems->lineage" => "Lineage gems",
        "sockets->general" => "Socketables",
        "xenotiering" => "League crafting",
        "uniques" => "Uniques",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn mv(ty: &str, name: &str, from: &str, to: &str, div: f64) -> Move {
        Move { ty: ty.into(), name: name.into(), from: from.into(), to: to.into(), div: Some(div), reason: "price".into() }
    }

    fn price(div: f64, volume: f64) -> Price {
        Price { div, volume, category: "Runes".into(), listings: None, source: None, icon: None }
    }

    fn unique(div: f64, listings: u32, source: &str) -> Price {
        Price { listings: Some(listings), source: Some(source.into()), ..price(div, 0.0) }
    }

    fn snap(league: &str, hour: u32, prices: &[(&str, Price)], uniques: &[(&str, Price)]) -> PriceSnapshot {
        let map = |v: &[(&str, Price)]| v.iter().map(|(n, p)| (n.to_string(), p.clone())).collect::<HashMap<_, _>>();
        PriceSnapshot {
            league: league.into(),
            fetched_at: format!("2026-12-15T{hour:02}:00:00Z").parse().unwrap(),
            ex_per_div: 147.0,
            prices: map(prices),
            group_prices: [("uniques".to_string(), map(uniques))].into(),
            empty_types: vec![],
            raw: Default::default(),
        }
    }

    fn with_prices(before: &PriceSnapshot, after: &PriceSnapshot) -> Summary {
        build(&[], Some(&PriceChange { before, after, min_volume: 1.0, min_listings: 5 }))
    }

    fn line<'a>(s: &'a Summary, label: &str) -> Option<&'a str> {
        s.lines.iter().find(|l| l.label.starts_with(label)).map(|l| l.text.as_str())
    }

    #[test]
    fn quiet_sync_is_one_headline() {
        let s = build(&[], None);
        assert_eq!(s, Summary { headline: "No tier changes".into(), lines: vec![] });
    }

    #[test]
    fn counts_and_top_tier_lines() {
        let s = build(
            &[
                mv("currency->essence", "Essence of Ice", "c", "b", 0.05),
                mv("currency->essence", "Essence of Haste", "c", "b", 0.04),
                mv("currency->essence", "Perfect Essence of Battle", "b", "s", 0.657),
                mv("sockets->general", "Emergent Vigour", "new", "s", 7.56),
                mv("uniques", "Heavy Belt", "t2", "t3", 0.5),
                mv("currency", "Vaal Orb", "s", "a", 0.2),
            ],
            None,
        );
        assert_eq!(s.headline, "6 tier changes: 3 up, 2 down, 1 new");
        assert_eq!(line(&s, "Now"), Some("Emergent Vigour (7.6 div), Perfect Essence of Battle (0.66 div)"));
        assert_eq!(line(&s, "Dropped"), Some("Heavy Belt (0.50 div)"), "S to A is still a top tier");
        assert_eq!(line(&s, "Most active"), Some("Essences, 3 up"));
    }

    #[test]
    fn long_lists_are_cut() {
        let moves: Vec<Move> = (0..6).map(|i| mv("currency", &format!("Orb {i}"), "c", "a", 1.0 + i as f64)).collect();
        let s = build(&moves, None);
        assert_eq!(line(&s, "Now"), Some("Orb 5 (6.0 div), Orb 4 (5.0 div), Orb 3 (4.0 div), Orb 2 (3.0 div) (+2 more)"));
        assert_eq!(line(&s, "Most active"), None, "one group only says nothing new");
    }

    #[test]
    fn price_lines_skip_thin_cheap_and_small_changes() {
        let before = snap(
            "L",
            0,
            &[("Riser", price(0.4, 50.0)), ("Faller", price(4.0, 50.0)), ("Thin", price(0.1, 2.0)), ("Cheap", price(0.001, 50.0)), ("Steady", price(1.0, 50.0))],
            &[("Utility Belt", unique(100.0, 40, "Mageblood")), ("Sapphire", unique(1.0, 40, "Old Jewel"))],
        );
        let after = snap(
            "L",
            3,
            &[("Riser", price(7.6, 50.0)), ("Faller", price(1.0, 50.0)), ("Thin", price(9.0, 50.0)), ("Cheap", price(0.4, 50.0)), ("Steady", price(1.2, 50.0)), ("Unseen", price(5.0, 50.0))],
            &[("Utility Belt", unique(200.0, 40, "Mageblood")), ("Sapphire", unique(9.0, 40, "New Jewel"))],
        );
        let s = with_prices(&before, &after);
        assert_eq!(s.lines[0].label, "Biggest price rises in 3 h");
        assert_eq!(s.lines[0].text, "Mageblood 100 → 200 div, Riser 0.40 → 7.6 div");
        assert_eq!(line(&s, "Biggest price falls"), Some("Faller 4.0 → 1.0 div"));
    }

    #[test]
    fn leagues_are_not_compared() {
        let s = with_prices(&snap("A", 0, &[("X", price(1.0, 50.0))], &[]), &snap("B", 3, &[("X", price(9.0, 50.0))], &[]));
        assert!(s.lines.is_empty());
    }
}
