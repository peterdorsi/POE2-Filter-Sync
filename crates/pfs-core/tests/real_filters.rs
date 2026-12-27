//! Tests against real NeverSink PoE2 filters. They run on whatever NeverSink files are in
//! the PoE2 filter folder (or `PFS_TEST_FILTER_DIR`) and fail when there are none, so a run
//! that checked nothing can't look like a pass.

use pfs_core::config::{Categories, Config, DEFAULT_CATEGORIES};
use pfs_core::parse::FilterDoc;
use pfs_core::render::{apply, validate, RenderOptions, StackOptions};
use pfs_core::tiering::{assign, ladder_membership, Price, TierInput, TierParams};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

fn filter_files() -> Vec<PathBuf> {
    let (dir, source) = match std::env::var_os("PFS_TEST_FILTER_DIR") {
        Some(d) => (PathBuf::from(d), "set by PFS_TEST_FILTER_DIR"),
        None => (
            Config::default().filter_dir().unwrap_or_else(|_| PathBuf::from("Documents/My Games/Path of Exile 2")),
            "the PoE2 filter folder, because PFS_TEST_FILTER_DIR isn't set",
        ),
    };
    let entries = std::fs::read_dir(&dir);
    let read_error = entries.as_ref().err().map(|e| format!(" The folder couldn't be read: {e}."));
    let mut v: Vec<PathBuf> = entries
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let n = p.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
                    n.starts_with("neversink") && n.ends_with(".filter")
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !v.is_empty(),
        "No NeverSink filters in \"{}\" ({source}).{} Nothing was tested. Set PFS_TEST_FILTER_DIR to a folder \
         that holds them; docs/RUNBOOK.md shows how to download them.",
        dir.display(),
        read_error.unwrap_or_default()
    );
    v.sort();
    v
}

fn cats() -> Categories {
    toml::from_str(DEFAULT_CATEGORIES).unwrap()
}

#[test]
fn round_trip_is_byte_identical() {
    for f in filter_files() {
        let text = std::fs::read_to_string(&f).unwrap();
        let doc = FilterDoc::parse(&text);
        assert_eq!(doc.render(), text, "round trip differs for {}", f.display());
        assert!(doc.tagged_block_count() > 300, "{} looks untagged", f.display());
    }
}

#[test]
fn managed_types_exist_and_retier_validates() {
    let files = filter_files();
    let c = cats();
    for f in files {
        let doc = FilterDoc::parse(&std::fs::read_to_string(&f).unwrap());
        let (ladders, members) = ladder_membership(&doc, &c.managed_types);
        for t in &c.managed_types {
            assert!(ladders.contains_key(t), "{t} missing in {}", f.display());
        }
        // Price every currency item at 10x the S threshold -> big upward moves (step-capped).
        let mut prices = HashMap::new();
        for name in members["currency"].keys() {
            prices.insert(name.clone(), Price { div: 5.0, volume: 100.0, category: "Currency".into(), listings: None, source: None, icon: None });
        }
        // a cheap splinter, so stacks of it reach higher tiers; currency orbs drop one at a time
        let cheap = "Simulacrum Splinter".to_string();
        prices.insert(cheap.clone(), Price { div: 0.03, volume: 100.0, category: "Fragments".into(), listings: None, source: None, icon: None });
        // and a brand-new essence to adopt
        prices.insert("Essence of Testing".into(), Price { div: 0.3, volume: 50.0, category: "Essences".into(), listings: None, source: None, icon: None });
        // Uniques: every hideable base is suddenly worth 50 div; plus a base NeverSink doesn't know.
        let mut uniq = HashMap::new();
        let unique = |div: f64| Price { div, volume: 0.0, category: "UniqueArmours".into(), listings: Some(20), source: Some("Test".into()), icon: None };
        let hideable: Vec<String> = members["uniques"].iter().filter(|(_, t)| *t == "hideable").map(|(n, _)| n.clone()).collect();
        assert!(!hideable.is_empty());
        for n in &hideable {
            uniq.insert(n.clone(), unique(50.0));
        }
        uniq.insert("Testing Greathelm".to_string(), unique(8.0));
        let groups: BTreeMap<String, HashMap<String, Price>> = [("uniques".to_string(), uniq)].into();
        let thr: BTreeMap<String, f64> =
            [("s", 0.5), ("a", 0.1), ("b", 0.02), ("c", 0.005), ("d", 0.001)].iter().map(|(k, v)| (k.to_string(), *v)).collect();
        let params = TierParams {
            thresholds: c.managed_types.iter().map(|t| (t.clone(), thr.clone())).collect(),
            min_volume: 1.0,
            min_listings: 5,
            margin: 0.15,
            runs: 2,
            max_step: 2,
            max_below_upstream: 1,
            league_start: false,
        };
        let empty = BTreeMap::new();
        let a = assign(&TierInput {
            reference: &doc,
            managed: &c.managed_types,
            prices: &prices,
            group_prices: &groups,
            pins: &empty,
            adopt: &c.adopt,
            prev: &BTreeMap::new(),
            params: &params,
        });
        assert!(!a.moves.is_empty());
        assert!(a.tiers["currency->essence"].contains_key("Essence of Testing"));
        assert_eq!(a.tiers["uniques"]["Testing Greathelm"], "t1");
        for n in &hideable {
            // hideable -> t1 is 3 steps; the step cap stops it at t2 unless NeverSink also lists it higher.
            assert!(matches!(a.tiers["uniques"][n].as_str(), "t1" | "t2"), "{n}");
        }
        let out = apply(
            &doc,
            &a,
            &RenderOptions { prices: &prices, group_prices: &groups, ex_per_div: 300.0, price_comments: true, stamp: vec!["test".into()], stacks: Some(StackOptions {
                styles: &c.stack_styles,
                sizes: &[3, 5, 10, 20],
                thresholds: &params.thresholds,
                min_volume: 1.0,
                limits: &BTreeMap::new(),
            }), import: Some("PFS_custom.filter".into()) },
        );
        validate(&doc, &out, &c.managed_types).unwrap();
        pfs_core::render::check_import(&out, Some("PFS_custom.filter")).unwrap();
        // Rendering our own output again keeps a single import.
        let again = apply(&FilterDoc::parse(&out.render()), &a, &RenderOptions { prices: &prices, group_prices: &groups, ex_per_div: 300.0, price_comments: true, stamp: vec!["test".into()], stacks: None, import: Some("PFS_custom.filter".into()) });
        pfs_core::render::check_import(&again, Some("PFS_custom.filter")).unwrap();
        let stack_blocks: Vec<_> = out.blocks().filter(|b| b.is_pfs_stack()).collect();
        assert!(
            stack_blocks.iter().any(|b| b.base_types().unwrap().contains(&cheap)),
            "no stack rule for {cheap} in {}",
            f.display()
        );
        assert!(stack_blocks.iter().all(|b| b.base_types().unwrap().iter().all(|n| !members["currency"].contains_key(n))));
        // Our rule must come before NeverSink's own blocks for the splinter.
        let first = out.blocks().position(|b| !b.is_commented() && b.base_types().unwrap_or_default().contains(&cheap)).unwrap();
        assert!(out.blocks().nth(first).unwrap().is_pfs_stack(), "{}", f.display());
        let (_, after) = ladder_membership(&out, &c.managed_types);
        for ty in ["currency", "uniques"] {
            for (name, tier) in &a.tiers[ty] {
                assert_eq!(after[ty].get(name), Some(tier), "{ty} {name}");
            }
        }
        // Untouched groups are byte-identical
        let non_managed = |d: &FilterDoc| {
            d.blocks()
                .filter(|b| b.tag.as_ref().is_some_and(|t| !c.managed_types.contains(&t.ty)))
                .map(|b| b.lines.join("\n"))
                .collect::<Vec<_>>()
        };
        assert_eq!(non_managed(&doc), non_managed(&out));
        // Re-parsing our own output and stripping our lines restores the same structure
        let mut re = FilterDoc::parse(&out.render());
        re.strip_pfs_lines();
        assert_eq!(re.blocks().count(), doc.blocks().count());
    }
}
