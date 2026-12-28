use anyhow::Result;
use clap::{Parser, Subcommand};
use pfs_core::config::{load_toml, save_toml, Categories, Config, Overrides, Paths};
use pfs_core::{base, history, install, ninja, ssf, stash, upstream, wealth};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "pfs", about = "Keep NeverSink's PoE2 loot filter tiered by live poe.ninja prices", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Fetch prices, re-tier and install the filters.
    Sync {
        /// Show what would change, like `pfs diff`.
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        league: Option<String>,
        /// Print only errors.
        #[arg(long)]
        quiet: bool,
    },
    /// Show the tier moves a sync would make. Leaves filters, bases and pins alone.
    ///
    /// It may still download NeverSink if none is pinned, and update the poe.ninja cache.
    Diff {
        #[arg(long)]
        league: Option<String>,
    },
    /// Last syncs, upstream and bases.
    Status,
    /// Restore filters from a backup (1 = before the last sync).
    Rollback {
        #[arg(default_value_t = 1)]
        n: usize,
    },
    /// List poe.ninja PoE2 leagues.
    Leagues,
    /// Pin an item to a tier (s, a, b, c, d, e).
    Pin { name: String, tier: String },
    /// Remove a pin.
    Unpin { name: String },
    /// FilterBlade base filters.
    #[command(subcommand)]
    Base(BaseCmd),
    /// NeverSink upstream release.
    #[command(subcommand)]
    Upstream(UpCmd),
    /// The extra filter for solo self-found characters.
    #[command(subcommand)]
    Ssf(SsfCmd),
    /// Read a screenshot of the Currency stash tab and show what it is worth.
    Wealth {
        image: PathBuf,
        /// Add the result to the wealth history.
        #[arg(long)]
        save: bool,
    },
    /// Config file helpers.
    #[command(subcommand)]
    Config(ConfigCmd),
}

#[derive(Subcommand)]
enum BaseCmd {
    /// Import a FilterBlade export as the base for its strictness.
    Import {
        file: PathBuf,
        #[arg(long)]
        strictness: Option<u8>,
        /// Keep tier differences vs NeverSink as pins (only if they are your own FilterBlade moves).
        #[arg(long)]
        pins: bool,
    },
    List,
    /// Go back to the plain NeverSink base for a strictness.
    Reset { strictness: u8 },
}

#[derive(Subcommand)]
enum UpCmd {
    /// Download a NeverSink release (latest by default).
    Update {
        #[arg(long)]
        tag: Option<String>,
        #[arg(long)]
        style: Option<String>,
    },
    /// Use NeverSink filters from a folder (default: your PoE2 filter folder).
    Seed {
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    Status,
}

#[derive(Subcommand)]
enum SsfCmd {
    /// Write the SSF filter on every sync.
    On {
        /// Build profile id (see `pfs ssf builds`).
        #[arg(long)]
        build: Option<String>,
    },
    /// Stop writing the SSF filter.
    Off,
    /// List build profiles.
    Builds,
    /// Print the SSF rules added to the base filter. Writes nothing.
    Show,
}

#[derive(Subcommand)]
enum ConfigCmd {
    Path,
    Show,
    /// Write a config.toml with all defaults.
    Init,
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let paths = Paths::from_env()?;
    let cfg: Config = load_toml(&paths.config())?;
    match cli.cmd {
        Cmd::Sync { dry_run, league, quiet } => {
            let r = pfs_core::sync(&paths, &pfs_core::SyncOptions { dry_run, league }).await?;
            if !quiet {
                print_report(&r);
            }
        }
        Cmd::Diff { league } => {
            let r = pfs_core::sync(&paths, &pfs_core::SyncOptions { dry_run: true, league }).await?;
            print_report(&r);
        }
        Cmd::Status => {
            println!("data folder:   {}", paths.root.display());
            println!("filter folder: {}", cfg.filter_dir()?.display());
            match upstream::UpstreamLock::load(&paths)? {
                Some(l) => println!("upstream:      NeverSink {} ({}, {})", l.tag, l.style, l.source),
                None => println!("upstream:      not downloaded yet"),
            }
            let b = base::load(&paths)?;
            for (n, info) in &b.active {
                println!("base {n}:        FilterBlade {} ({} pins)", info.version, info.derived_pins);
            }
            for r in history::recent(&paths, 5) {
                let t = r.at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M");
                if r.ok {
                    println!("{t}  ok    {} moves  {}", r.moves.len(), r.league.unwrap_or_default());
                } else {
                    println!("{t}  FAIL  {}", r.error.unwrap_or_default());
                }
            }
        }
        Cmd::Rollback { n } => {
            for p in install::rollback(&paths, &cfg.filter_dir()?, n)? {
                println!("restored {}", p.display());
            }
        }
        Cmd::Leagues => {
            for l in ninja::leagues(&ninja::client()?).await? {
                println!("{}", l.name);
            }
            println!("auto -> {}", ninja::pick_league("auto", &ninja::leagues(&ninja::client()?).await?));
        }
        Cmd::Pin { name, tier } => {
            let tier = tier.to_ascii_lowercase();
            anyhow::ensure!(pfs_core::tiering::ladder_index(&tier).is_some(), "tier must be one of s a b c d e (uniques: t1 t2 t3 hideable)");
            let mut o: Overrides = load_toml(&paths.overrides())?;
            o.pins.insert(name.clone(), tier.clone());
            save_toml(&paths.overrides(), &o)?;
            println!("pinned {name} -> {tier}");
        }
        Cmd::Unpin { name } => {
            let mut o: Overrides = load_toml(&paths.overrides())?;
            let had = o.pins.remove(&name).is_some();
            save_toml(&paths.overrides(), &o)?;
            println!("{}", if had { "removed" } else { "no such pin" });
        }
        Cmd::Base(b) => match b {
            BaseCmd::Import { file, strictness, pins } => {
                let up = upstream::ensure(&paths, &cfg.upstream_style, &cfg.filter_dir()?).await?;
                let cats = Categories::load(&paths)?;
                let r = base::import(&paths, &file, strictness, pins, &up, &cats).await?;
                if r.unchanged {
                    println!("strictness {} base unchanged", r.strictness);
                }
                for w in &r.warnings {
                    println!("warning: {w}");
                }
                println!(
                    "imported strictness {} (NeverSink {}): {} tier differences vs NeverSink, {} kept as pins",
                    r.strictness,
                    r.version,
                    r.candidates.len(),
                    r.derived_pins.len()
                );
                if !pins && !r.candidates.is_empty() {
                    println!("  (re-run with --pins to keep them; only do that if they are moves you made in FilterBlade)");
                }
            }
            BaseCmd::List => {
                let b = base::load(&paths)?;
                for n in 0..7u8 {
                    match b.active.get(&n.to_string()) {
                        Some(i) => println!("{n}: FilterBlade {} from {} ({} pins)", i.version, i.source_file, i.derived_pins),
                        None => println!("{n}: NeverSink upstream"),
                    }
                }
            }
            BaseCmd::Reset { strictness } => {
                let had = base::reset(&paths, strictness)?;
                println!("{}", if had { "reset to NeverSink upstream" } else { "was already NeverSink upstream" });
            }
        },
        Cmd::Upstream(u) => match u {
            UpCmd::Update { tag, style } => {
                let tag = match tag {
                    Some(t) => t,
                    None => upstream::latest_release().await?.tag_name,
                };
                let style = style.unwrap_or_else(|| upstream::resolve_style(&cfg.upstream_style, &cfg.filter_dir().unwrap_or_default()));
                let before = upstream::UpstreamLock::load(&paths)?;
                let l = upstream::download(&paths, &tag, &style).await?;
                println!("upstream now NeverSink {} ({}), {} files", l.tag, l.style, l.files.len());
                if let Some(b) = before {
                    if b.tag != l.tag && !base::load(&paths)?.active.is_empty() {
                        println!("note: your FilterBlade bases were built on {}; re-export them from FilterBlade to pick up {}", b.tag, l.tag);
                    }
                }
            }
            UpCmd::Seed { dir } => {
                let dir = dir.unwrap_or(cfg.filter_dir()?);
                let l = upstream::seed_from_dir(&paths, &dir)?;
                println!("upstream now {} ({}), {} files", l.tag, l.style, l.files.len());
            }
            UpCmd::Status => match upstream::UpstreamLock::load(&paths)? {
                Some(l) => {
                    println!("pinned: {} ({}, {})", l.tag, l.style, l.source);
                    if let Ok(r) = upstream::latest_release().await {
                        println!("latest: {}{}", r.tag_name, if r.tag_name == l.tag { " (up to date)" } else { " (update available)" });
                    }
                }
                None => println!("no upstream pinned yet"),
            },
        },
        Cmd::Ssf(s) => match s {
            SsfCmd::On { build } => {
                let mut c = cfg.clone();
                c.ssf.enabled = true;
                if let Some(b) = build {
                    c.ssf.build = b;
                }
                ssf::load_build(&paths, &c.ssf.build)?;
                save_toml(&paths.config(), &c)?;
                println!("SSF filter on, build {}; run `pfs sync` to write it", c.ssf.build);
            }
            SsfCmd::Off => {
                let mut c = cfg.clone();
                c.ssf.enabled = false;
                save_toml(&paths.config(), &c)?;
                println!("SSF filter off; the existing file stays until you delete it");
            }
            SsfCmd::Builds => {
                for b in ssf::list_builds(&paths) {
                    println!("{b}{}", if b == cfg.ssf.build { " (selected)" } else { "" });
                }
            }
            SsfCmd::Show => {
                let up = upstream::ensure(&paths, &cfg.upstream_style, &cfg.filter_dir()?).await?;
                let known = ninja::load_latest_snapshot(&paths.snapshots_dir()).map(|s| s.item_names()).unwrap_or_default();
                let (doc, skipped) = pfs_core::sync::build_ssf(&paths, &cfg, &up, &known)?;
                for b in doc.blocks().filter(|b| b.is_pfs_rule()) {
                    println!("{}\n", b.lines.join("\n"));
                }
                if !skipped.is_empty() {
                    println!("left out (unknown names): {}", skipped.join(", "));
                }
            }
        },
        Cmd::Wealth { image, save } => {
            let r = stash::read(&paths, std::fs::read(&image)?).await?;
            let mut total = 0.0;
            for i in &r.items {
                let value = i.div.map(|d| d * i.qty as f64);
                total += value.unwrap_or(0.0);
                println!(
                    "{:>6}{} {:<32}{} {}",
                    i.qty,
                    if i.qty_sure { ' ' } else { '?' },
                    i.name.as_deref().unwrap_or("(unknown item)"),
                    if i.name_sure { ' ' } else { '?' },
                    value.map_or("no price".to_string(), |v| format!("{v:.3} div")),
                );
            }
            println!("total {total:.2} div · {} · prices from {}", r.league, r.prices_at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M"));
            for w in &r.warnings {
                println!("warning: {w}");
            }
            if save {
                anyhow::ensure!(
                    r.items.iter().all(|i| i.qty_sure && i.name_sure),
                    "not saved: some slots are uncertain (marked ?). Check them on the app's Wealth page instead"
                );
                let snap = ninja::load_latest_snapshot(&paths.snapshots_dir()).ok_or_else(|| anyhow::anyhow!("no prices yet"))?;
                let counts: Vec<(String, u32)> = r.items.iter().filter_map(|i| Some((i.name.clone()?, i.qty))).collect();
                wealth::save(&paths, &counts, &snap)?;
                println!("saved");
            }
        }
        Cmd::Config(c) => match c {
            ConfigCmd::Path => println!("{}", paths.config().display()),
            ConfigCmd::Show => println!("{}", toml_string(&cfg)?),
            ConfigCmd::Init => {
                if paths.config().exists() {
                    println!("{} already exists", paths.config().display());
                } else {
                    save_toml(&paths.config(), &Config::default())?;
                    println!("wrote {}", paths.config().display());
                }
            }
        },
    }
    Ok(())
}

fn toml_string(cfg: &Config) -> Result<String> {
    Ok(toml::to_string_pretty(cfg)?)
}

fn print_report(r: &pfs_core::SyncReport) {
    println!(
        "{} · league {} · upstream {} · {} priced items · {} stack rules{}",
        if r.dry_run { "DRY RUN" } else { "synced" },
        r.league,
        r.upstream,
        r.priced_items,
        r.stack_rules,
        if r.league_start { " · league-start mode" } else { "" }
    );
    println!("{}", r.summary.headline);
    for l in &r.summary.lines {
        println!("  {}: {}", l.label, l.text);
    }
    if !r.moves.is_empty() {
        println!();
    }
    for m in &r.moves {
        let price = m.div.map(|d| format!("{d:.4} div")).unwrap_or_else(|| "-".into());
        println!("  {:<40} {:<22} {:>3} -> {:<3} {:>14}  {}", m.name, m.ty, m.from, m.to, price, m.reason);
    }
    for w in &r.warnings {
        println!("warning: {w}");
    }
    for p in &r.written {
        println!("wrote {p}");
    }
}
