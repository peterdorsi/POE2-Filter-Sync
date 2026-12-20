//! The sync pipeline shared by the tray app and the CLI.

use crate::base;
use crate::config::{load_json, load_toml, save_json, Categories, Config, DerivedPins, Overrides, Paths};
use crate::history::{self, SyncRecord};
use crate::install;
use crate::ninja;
use crate::render::{self, RenderOptions, StackOptions};
use crate::summary::{self, PriceChange, Summary};
use crate::tiering::{self, Move, TierInput, TierParams, TierState};
use crate::upstream;
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub struct SyncOptions {
    pub dry_run: bool,
    pub league: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncReport {
    pub at: chrono::DateTime<chrono::Utc>,
    pub league: String,
    pub league_start: bool,
    pub upstream: String,
    pub moves: Vec<Move>,
    pub summary: Summary,
    pub rates: Option<ninja::Rates>,
    /// Moves into S or A from a lower tier (toast-worthy).
    pub high_tier: Vec<Move>,
    pub written: Vec<String>,
    pub warnings: Vec<String>,
    pub dry_run: bool,
    pub priced_items: usize,
    /// Stack rules added (largest count over the strictness levels).
    #[serde(default)]
    pub stack_rules: usize,
}

pub async fn sync(paths: &Paths, opts: &SyncOptions) -> Result<SyncReport> {
    let res = sync_inner(paths, opts).await;
    if !opts.dry_run {
        let rec = match &res {
            Ok(r) => SyncRecord {
                at: r.at,
                ok: true,
                error: None,
                league: Some(r.league.clone()),
                upstream: Some(r.upstream.clone()),
                moves: r.moves.clone(),
                summary: Some(r.summary.clone()),
                rates: r.rates,
                written: r.written.clone(),
                warnings: r.warnings.clone(),
            },
            Err(e) => SyncRecord {
                at: chrono::Utc::now(),
                ok: false,
                error: Some(format!("{e:#}")),
                league: None,
                upstream: None,
                moves: vec![],
                summary: None,
                rates: None,
                written: vec![],
                warnings: vec![],
            },
        };
        let _ = history::append(paths, &rec);
    }
    res
}

async fn sync_inner(paths: &Paths, opts: &SyncOptions) -> Result<SyncReport> {
    std::fs::create_dir_all(&paths.root)?;
    let cfg: Config = load_toml(&paths.config())?;
    let cats = Categories::load(paths)?;
    let overrides: Overrides = load_toml(&paths.overrides())?;
    let mut state: TierState = load_json(&paths.state())?;
    let filter_dir = cfg.filter_dir()?;
    let mut warnings = Vec::new();

    let up = upstream::ensure(paths, &cfg.upstream_style, &filter_dir).await.context("loading NeverSink upstream")?;
    for r in base::import_dropped(paths, &up, &cats).await {
        match r {
            Ok(rep) => warnings.push(format!(
                "imported FilterBlade base for strictness {} ({} tier differences vs NeverSink not pinned)",
                rep.strictness,
                rep.candidates.len()
            )),
            Err(e) => warnings.push(format!("FilterBlade import failed: {e:#}")),
        }
    }
    let derived: DerivedPins = load_toml(&paths.derived_pins())?;

    let client = ninja::client()?;
    let league = match &opts.league {
        Some(l) => l.clone(),
        None if cfg.league.eq_ignore_ascii_case("auto") || cfg.league.trim().is_empty() => {
            let leagues = ninja::leagues(&client).await.context("fetching league list")?;
            ninja::pick_league(&cfg.league, &leagues)
        }
        None => cfg.league.trim().to_string(),
    };
    let cache_dir = paths.cache_dir();
    let plan = ninja::FetchPlan {
        exchange: &cats.ninja_types,
        stash: &cats.stash,
        min_listings: cfg.min_listings,
        cache_dir: Some(&cache_dir),
    };
    let snap = ninja::fetch_prices(&client, &league, &plan).await?;
    for t in &snap.empty_types {
        warnings.push(if t.starts_with("uniques") {
            "poe.ninja only prices uniques during challenge leagues; uniques keep their current tiers for now".to_string()
        } else {
            format!("poe.ninja has no prices for {t} right now; those items keep their current tiers")
        });
    }
    // Read before this sync's own prices are saved over it as the latest.
    let before = ninja::load_latest_snapshot(&paths.snapshots_dir());
    if !opts.dry_run {
        let _ = ninja::save_snapshot(&paths.snapshots_dir(), &snap, cfg.keep_snapshot_days);
    }

    let now = chrono::Utc::now();
    let mut seen_at = state.league_seen_at;
    if state.league.as_deref() != Some(league.as_str()) {
        seen_at = if state.league.is_some() { Some(now) } else { None };
    }
    let league_start = seen_at
        .map(|t| (now - t).num_minutes() as f64 / 60.0 < cfg.league_start_hours)
        .unwrap_or(false);

    let available = up.available();
    let ref_n = *available.iter().min().context("upstream has no filter files")?;
    let reference = up.load_doc(paths, ref_n)?;

    let thresholds: BTreeMap<String, BTreeMap<String, f64>> =
        cats.managed_types.iter().map(|t| (t.clone(), cfg.thresholds_for(t))).collect();
    let params = TierParams {
        thresholds,
        min_volume: cfg.min_volume,
        min_listings: cfg.min_listings,
        margin: cfg.hysteresis_margin,
        runs: cfg.hysteresis_runs.max(1),
        max_step: cfg.max_step.max(1),
        max_below_upstream: cfg.max_below_upstream,
        league_start,
    };
    let mut pins = derived.merged();
    pins.extend(overrides.pins.iter().map(|(k, v)| (k.clone(), v.to_ascii_lowercase())));
    let prev = if state.league.as_deref() == Some(league.as_str()) { state.items.clone() } else { BTreeMap::new() };
    let assignment = tiering::assign(&TierInput {
        reference: &reference,
        managed: &cats.managed_types,
        prices: &snap.prices,
        group_prices: &snap.group_prices,
        pins: &pins,
        adopt: &cats.adopt,
        prev: &prev,
        params: &params,
    });

    let mut strictness = cfg.strictness.clone();
    strictness.sort();
    strictness.dedup();
    let stamp_time = now.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M");
    let mut outputs = Vec::new();
    let mut stack_rules = 0;
    let stack_limits = crate::config::StackLimits::load(paths)?;
    let custom = cfg.custom_rules.then(|| install::custom_rules_name(&cfg.output_prefix));
    if custom.as_deref().is_some_and(|f| f.contains('"')) {
        anyhow::bail!("the filter name prefix can't contain a quote");
    }
    for n in strictness {
        if !available.contains(&n) && !base::active_file(paths, n).exists() {
            warnings.push(format!("no base filter for strictness {n}; skipped"));
            continue;
        }
        let (base_doc, src) = base::load_base(paths, &up, n)?;
        let opts_r = RenderOptions {
            prices: &snap.prices,
            group_prices: &snap.group_prices,
            ex_per_div: snap.ex_per_div,
            price_comments: cfg.price_comments,
            stamp: vec![
                format!("poe2-filter-sync · generated {stamp_time} · league {league} · base {src}"),
                "Do not edit this file: it is regenerated. Put your own rules in the imported file below, customise in FilterBlade and import, or pin items in the app."
                    .to_string(),
            ],
            stacks: cfg.stack_tiers.then(|| StackOptions {
                styles: &cats.stack_styles,
                sizes: &cfg.stack_sizes,
                thresholds: &params.thresholds,
                min_volume: cfg.min_volume,
                limits: &stack_limits.limits,
            }),
            import: custom.clone(),
        };
        let out = render::apply(&base_doc, &assignment, &opts_r);
        stack_rules = stack_rules.max(out.blocks().filter(|b| b.is_pfs_stack()).count());
        render::validate(&base_doc, &out, &cats.managed_types)
            .and_then(|_| render::check_import(&out, custom.as_deref()))
            .with_context(|| format!("strictness {n} ({src})"))?;
        outputs.push((n, out.render()));
    }

    let mut written = Vec::new();
    if !opts.dry_run {
        written = install::install(paths, &filter_dir, &cfg.output_prefix, &outputs, cfg.keep_backups)?
            .into_iter()
            .map(|p| p.display().to_string())
            .collect();
        if cfg.custom_rules {
            if let Err(e) = install::ensure_custom_rules(&filter_dir, &cfg.output_prefix) {
                warnings.push(format!("couldn't create your custom rules file: {e:#}"));
            }
        }
        state.items = assignment.state.clone();
        state.league = Some(league.clone());
        state.league_seen_at = seen_at;
        save_json(&paths.state(), &state)?;
    }

    let high_tier = assignment.moves.iter().filter(|m| summary::reached_top(m)).cloned().collect();
    let change = before.as_ref().map(|before| PriceChange {
        before,
        after: &snap,
        min_volume: cfg.min_volume,
        min_listings: cfg.min_listings,
    });
    let summary = summary::build(&assignment.moves, change.as_ref());
    Ok(SyncReport {
        at: now,
        league,
        league_start,
        upstream: up.tag.clone(),
        moves: assignment.moves,
        summary,
        rates: snap.rates(),
        high_tier,
        written,
        warnings,
        dry_run: opts.dry_run,
        priced_items: snap.prices.len() + snap.group_prices.values().map(|m| m.len()).sum::<usize>(),
        stack_rules,
    })
}
