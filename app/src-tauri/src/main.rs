#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use chrono::{DateTime, Utc};
use pfs_core::base::{self, Bases, ImportReport};
use pfs_core::config::{load_toml, save_toml, Categories, Config, DerivedPins, Overrides, Paths, STRICTNESS_NAMES};
use pfs_core::history::{self, SyncRecord};
use pfs_core::tiering::{ladder_index, TierState};
use pfs_core::upstream::{self, UpstreamLock};
use pfs_core::wealth::{self, WealthRecord};
use pfs_core::{install, ninja, stash, SyncOptions, SyncReport};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent, Wry};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

#[derive(Debug, Clone, Default, Serialize)]
struct Status {
    syncing: bool,
    last_ok_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    league: Option<String>,
    last_moves: usize,
    next_at: Option<DateTime<Utc>>,
    paused: bool,
    latest_upstream: Option<String>,
    #[serde(skip)]
    last_upstream_check: Option<DateTime<Utc>>,
    #[serde(skip)]
    notified_tag: Option<String>,
}

mod reload;

struct AppState {
    paths: Paths,
    syncing: AtomicBool,
    wake: tokio::sync::Notify,
    status: Mutex<Status>,
    tray_status: Mutex<Option<MenuItem<Wry>>>,
    pause_item: Mutex<Option<CheckMenuItem<Wry>>>,
}

impl AppState {
    fn new(paths: Paths) -> AppState {
        let mut status = Status::default();
        for r in history::recent(&paths, 50) {
            if status.last_attempt_at.is_none() {
                status.last_attempt_at = Some(r.at);
                if !r.ok {
                    status.last_error = r.error.clone();
                }
            }
            if r.ok {
                status.last_ok_at = Some(r.at);
                status.league = r.league.clone();
                status.last_moves = r.moves.len();
                break;
            }
        }
        AppState {
            paths,
            syncing: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
            status: Mutex::new(status),
            tray_status: Mutex::new(None),
            pause_item: Mutex::new(None),
        }
    }
    /// For anything that writes files: fails when `config.toml` can't be read.
    fn load_config(&self) -> Result<Config, String> {
        Config::load(&self.paths).map_err(err)
    }
    /// For display and timing only: defaults stand in when the file can't be read.
    fn config(&self) -> Config {
        Config::load(&self.paths).unwrap_or_default()
    }
}

fn err<E: std::fmt::Display>(e: E) -> String {
    format!("{e:#}")
}

fn local(t: DateTime<Utc>) -> String {
    t.with_timezone(&chrono::Local).format("%H:%M").to_string()
}

fn status_line(s: &Status) -> String {
    if s.syncing {
        return "Syncing…".into();
    }
    let mut parts = Vec::new();
    match (&s.last_error, s.last_ok_at) {
        (Some(_), _) => parts.push("Last sync failed".to_string()),
        (None, Some(t)) => parts.push(format!("Synced {}", local(t))),
        (None, None) => parts.push("Not synced yet".to_string()),
    }
    if s.paused {
        parts.push("paused".into());
    } else if let Some(n) = s.next_at {
        parts.push(format!("next {}", local(n)));
    }
    if let Some(l) = &s.league {
        parts.push(l.clone());
    }
    parts.join(" · ")
}

fn refresh_tray(app: &AppHandle) {
    let st = app.state::<AppState>();
    let s = st.status.lock().unwrap().clone();
    let line = status_line(&s);
    if let Some(item) = st.tray_status.lock().unwrap().as_ref() {
        let _ = item.set_text(&line);
    }
    if let Some(item) = st.pause_item.lock().unwrap().as_ref() {
        let _ = item.set_checked(s.paused);
    }
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(format!("PoE2 Filter Sync — {line}")));
    }
    let _ = app.emit("status", &s);
}

fn toast(app: &AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

async fn run_sync(app: &AppHandle, dry_run: bool) -> Result<SyncReport, String> {
    let st = app.state::<AppState>();
    if st.syncing.swap(true, Ordering::SeqCst) {
        return Err("a sync is already running".into());
    }
    st.status.lock().unwrap().syncing = true;
    refresh_tray(app);
    let res = pfs_core::sync(&st.paths, &SyncOptions { dry_run, league: None }).await;
    st.syncing.store(false, Ordering::SeqCst);
    let cfg = st.config();
    {
        let mut s = st.status.lock().unwrap();
        s.syncing = false;
        if !dry_run {
            s.last_attempt_at = Some(Utc::now());
            match &res {
                Ok(r) => {
                    s.last_ok_at = Some(r.at);
                    s.last_error = None;
                    s.league = Some(r.league.clone());
                    s.last_moves = r.moves.len();
                }
                Err(e) => s.last_error = Some(err(e)),
            }
        }
    }
    if !dry_run {
        match &res {
            Ok(r) => {
                if cfg.toasts.high_tier && !r.high_tier.is_empty() {
                    let names: Vec<String> =
                        r.high_tier.iter().take(4).map(|m| format!("{} → {}", m.name, m.to.to_uppercase())).collect();
                    let more = if r.high_tier.len() > 4 { format!(" (+{} more)", r.high_tier.len() - 4) } else { String::new() };
                    toast(app, "Items worth picking up now", &format!("{}{more}\n{}", names.join(", "), r.summary.headline));
                }
                if cfg.toasts.updated && !r.moves.is_empty() {
                    toast(
                        app,
                        "Filters updated",
                        &format!("{}. Type /reloaditemfilter in PoE2's chat (or press your reload key) to load it.", r.summary.headline),
                    );
                }
            }
            Err(e) => {
                if cfg.toasts.failure {
                    let msg = err(e);
                    toast(app, "Filter sync failed", &msg.chars().take(180).collect::<String>());
                }
            }
        }
        st.wake.notify_one();
    }
    refresh_tray(app);
    res.map_err(err)
}

async fn check_upstream(app: &AppHandle) {
    let st = app.state::<AppState>();
    let due = st
        .status
        .lock()
        .unwrap()
        .last_upstream_check
        .map(|t| Utc::now() - t > chrono::Duration::hours(24))
        .unwrap_or(true);
    if !due {
        return;
    }
    let Ok(rel) = upstream::latest_release().await else { return };
    let pinned = UpstreamLock::load(&st.paths).ok().flatten().map(|l| l.tag);
    let notify = {
        let mut s = st.status.lock().unwrap();
        s.last_upstream_check = Some(Utc::now());
        s.latest_upstream = Some(rel.tag_name.clone());
        let newer = pinned.as_deref().is_some_and(|p| p != rel.tag_name);
        let fresh = s.notified_tag.as_deref() != Some(rel.tag_name.as_str());
        if newer && fresh {
            s.notified_tag = Some(rel.tag_name.clone());
        }
        newer && fresh
    };
    if notify && st.config().toasts.upstream {
        toast(app, "New NeverSink filter release", &format!("NeverSink {} is out. Open PoE2 Filter Sync → Bases to update.", rel.tag_name));
    }
    refresh_tray(app);
}

async fn scheduler(app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(15)).await;
    // After an update that prices more item types, sync once without waiting for the interval.
    let mut catch_up = {
        let paths = &app.state::<AppState>().paths;
        pfs_core::config::Categories::load(paths).is_ok_and(|c| {
            ninja::load_latest_snapshot(&paths.snapshots_dir()).is_some_and(|s| !s.missing_types(&c.ninja_types).is_empty())
        })
    };
    loop {
        let st = app.state::<AppState>();
        let cfg = st.config();
        let (last_attempt, failed) = {
            let s = st.status.lock().unwrap();
            (s.last_attempt_at, s.last_error.is_some())
        };
        // At most one poe.ninja refresh per hour, whatever the setting says.
        let mut interval = chrono::Duration::minutes((cfg.interval_hours.max(1.0) * 60.0) as i64);
        if failed {
            interval = interval.min(chrono::Duration::minutes(30));
        }
        let next = last_attempt.filter(|_| !catch_up).map(|t| t + interval).unwrap_or_else(Utc::now);
        {
            let mut s = st.status.lock().unwrap();
            s.next_at = Some(next);
            s.paused = cfg.paused;
        }
        refresh_tray(&app);
        if cfg.paused {
            st.wake.notified().await;
            continue;
        }
        let wait = (next - Utc::now()).to_std().unwrap_or(Duration::ZERO);
        tokio::select! {
            _ = tokio::time::sleep(wait) => {
                catch_up = false;
                let _ = run_sync(&app, false).await;
                check_upstream(&app).await;
            }
            _ = st.wake.notified() => {}
        }
    }
}

// ---------- commands ----------

#[derive(Serialize)]
struct UiState {
    config: Config,
    /// Why `config.toml` can't be read. `config` then holds defaults.
    config_error: Option<String>,
    defaults: Config,
    pins: BTreeMap<String, String>,
    derived_pins: BTreeMap<String, String>,
    bases: Bases,
    upstream: Option<UpstreamLock>,
    status: Status,
    status_line: String,
    history: Vec<SyncRecord>,
    managed_types: Vec<String>,
    /// Built-in thresholds for groups with their own scale (uniques).
    type_defaults: BTreeMap<String, BTreeMap<String, f64>>,
    strictness_names: Vec<&'static str>,
    /// SSF build profile ids.
    ssf_builds: Vec<String>,
    filter_dir: String,
    data_dir: String,
    autostart: bool,
    version: &'static str,
    /// Exchange rates of the latest prices.
    rates: Option<ninja::Rates>,
}

#[tauri::command]
fn get_state(app: AppHandle) -> Result<UiState, String> {
    let st = app.state::<AppState>();
    let (config, config_error) = match st.load_config() {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    };
    let overrides: Overrides = load_toml(&st.paths.overrides()).map_err(err)?;
    let derived: DerivedPins = load_toml(&st.paths.derived_pins()).map_err(err)?;
    let status = st.status.lock().unwrap().clone();
    Ok(UiState {
        filter_dir: config.filter_dir().map(|p| p.display().to_string()).unwrap_or_default(),
        config,
        config_error,
        defaults: Config::default(),
        pins: overrides.pins,
        derived_pins: derived.merged(),
        bases: base::load(&st.paths).map_err(err)?,
        upstream: UpstreamLock::load(&st.paths).map_err(err)?,
        status_line: status_line(&status),
        status,
        history: history::recent(&st.paths, 30),
        type_defaults: Categories::load(&st.paths)
            .map_err(err)?
            .managed_types
            .iter()
            .filter_map(|t| pfs_core::config::builtin_thresholds(t).map(|d| (t.clone(), d)))
            .collect(),
        managed_types: Categories::load(&st.paths).map_err(err)?.managed_types,
        strictness_names: STRICTNESS_NAMES.to_vec(),
        ssf_builds: pfs_core::ssf::list_builds(&st.paths),
        rates: ninja::load_latest_snapshot(&st.paths.snapshots_dir()).and_then(|s| s.rates()),
        data_dir: st.paths.root.display().to_string(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[tauri::command]
fn save_config(app: AppHandle, config: Config) -> Result<(), String> {
    reload::check_key(&config.reload_hotkey)?;
    let st = app.state::<AppState>();
    config.save(&st.paths).map_err(err)?;
    let al = app.autolaunch();
    let on = al.is_enabled().unwrap_or(false);
    if config.start_at_login && !on {
        al.enable().map_err(err)?;
    } else if !config.start_at_login && on {
        al.disable().map_err(err)?;
    }
    st.status.lock().unwrap().paused = config.paused;
    st.wake.notify_one();
    refresh_tray(&app);
    Ok(())
}

#[derive(Serialize)]
struct Leagues {
    leagues: Vec<String>,
    auto: String,
}

#[tauri::command]
async fn list_leagues() -> Result<Leagues, String> {
    let c = ninja::client().map_err(err)?;
    let l = ninja::leagues(&c).await.map_err(err)?;
    Ok(Leagues { auto: ninja::pick_league("auto", &l), leagues: l.into_iter().map(|x| x.name).collect() })
}

#[tauri::command]
async fn sync_now(app: AppHandle, dry_run: bool) -> Result<SyncReport, String> {
    run_sync(&app, dry_run).await
}

#[tauri::command]
fn rollback(app: AppHandle, n: usize) -> Result<Vec<String>, String> {
    let st = app.state::<AppState>();
    let dir = st.load_config()?.filter_dir().map_err(err)?;
    Ok(install::rollback(&st.paths, &dir, n).map_err(err)?.into_iter().map(|p| p.display().to_string()).collect())
}

#[tauri::command]
async fn import_base(app: AppHandle, strictness: Option<u8>, keep_pins: bool) -> Result<Option<ImportReport>, String> {
    let picker = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        picker.dialog().file().set_title("Choose a FilterBlade export").add_filter("Item filter", &["filter"]).blocking_pick_file()
    })
    .await
    .map_err(err)?;
    let Some(file) = picked else { return Ok(None) };
    let path = file.into_path().map_err(err)?;
    let st = app.state::<AppState>();
    let cfg = st.load_config()?;
    let up = upstream::ensure(&st.paths, &cfg.upstream_style, &cfg.filter_dir().map_err(err)?).await.map_err(err)?;
    let cats = Categories::load(&st.paths).map_err(err)?;
    base::import(&st.paths, &path, strictness, keep_pins, &up, &cats).await.map(Some).map_err(err)
}

#[tauri::command]
fn reset_base(app: AppHandle, strictness: u8) -> Result<bool, String> {
    base::reset(&app.state::<AppState>().paths, strictness).map_err(err)
}

#[tauri::command]
fn set_pin(app: AppHandle, name: String, tier: String) -> Result<(), String> {
    let tier = tier.to_ascii_lowercase();
    if ladder_index(&tier).is_none() {
        return Err("tier must be one of s a b c d e (uniques: t1 t2 t3 hideable)".into());
    }
    let p = app.state::<AppState>().paths.overrides();
    let mut o: Overrides = load_toml(&p).map_err(err)?;
    o.pins.insert(name, tier);
    save_toml(&p, &o).map_err(err)
}

#[tauri::command]
fn remove_pin(app: AppHandle, name: String) -> Result<(), String> {
    let p = app.state::<AppState>().paths.overrides();
    let mut o: Overrides = load_toml(&p).map_err(err)?;
    o.pins.remove(&name);
    save_toml(&p, &o).map_err(err)
}

#[derive(Serialize)]
struct ItemRow {
    name: String,
    ty: String,
    tier: String,
    div: Option<f64>,
    volume: Option<f64>,
    /// Uniques: listings behind the price, and which unique set it.
    listings: Option<u32>,
    source: Option<String>,
    pinned: Option<String>,
}

#[tauri::command]
fn search_items(app: AppHandle, query: String) -> Result<Vec<ItemRow>, String> {
    let st = app.state::<AppState>();
    let state: TierState = pfs_core::config::load_json(&st.paths.state()).map_err(err)?;
    let snap = ninja::load_latest_snapshot(&st.paths.snapshots_dir());
    let pins: Overrides = load_toml(&st.paths.overrides()).map_err(err)?;
    let q = query.to_lowercase();
    let mut rows: Vec<ItemRow> = state
        .items
        .iter()
        .filter_map(|(key, s)| {
            let (ty, name) = key.split_once('|')?;
            if !q.is_empty() && !name.to_lowercase().contains(&q) {
                return None;
            }
            let price = snap.as_ref().and_then(|sn| {
                let p = match sn.group_prices.get(ty) {
                    Some(m) => m.get(name),
                    None => sn.prices.get(name),
                };
                p.cloned()
            });
            Some(ItemRow {
                name: name.to_string(),
                ty: ty.to_string(),
                tier: s.tier.clone(),
                div: price.as_ref().map(|p| p.div),
                volume: price.as_ref().map(|p| p.volume),
                listings: price.as_ref().and_then(|p| p.listings),
                source: price.as_ref().and_then(|p| p.source.clone()),
                pinned: pins.pins.get(name).cloned(),
            })
        })
        .collect();
    rows.sort_by(|a, b| b.div.unwrap_or(0.0).partial_cmp(&a.div.unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
    rows.truncate(200);
    Ok(rows)
}

#[derive(Deserialize)]
struct ArtRequest {
    ty: String,
    name: String,
}

/// Item art as data URLs, keyed "type|name". Art is downloaded once and is
/// cached in cache\art; items without art (or that fail to download) are left out.
#[tauri::command]
async fn item_art(app: AppHandle, items: Vec<ArtRequest>) -> Result<HashMap<String, String>, String> {
    use base64::Engine;
    let paths = app.state::<AppState>().paths.clone();
    let Some(snap) = ninja::load_latest_snapshot(&paths.snapshots_dir()) else { return Ok(HashMap::new()) };
    let client = ninja::client().map_err(err)?;
    let dir = paths.art_dir();
    let mut out = HashMap::new();
    for it in items.iter().take(250) {
        let Some(url) = pfs_core::art::icon_url(&snap, &it.ty, &it.name) else { continue };
        match pfs_core::art::get(&client, &dir, url).await {
            Ok((bytes, fresh)) => {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                out.insert(format!("{}|{}", it.ty, it.name), format!("data:{};base64,{b64}", pfs_core::art::mime(&bytes).unwrap_or("image/png")));
                if fresh {
                    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
                }
            }
            Err(_) => continue,
        }
    }
    Ok(out)
}

#[derive(Serialize)]
struct WealthState {
    /// Oldest first.
    history: Vec<WealthRecord>,
    /// Price of one, in divines, for every item poe.ninja lists.
    prices: BTreeMap<String, f64>,
}

#[tauri::command]
fn wealth_state(app: AppHandle) -> WealthState {
    let paths = &app.state::<AppState>().paths;
    WealthState {
        history: wealth::history(paths),
        prices: ninja::load_latest_snapshot(&paths.snapshots_dir())
            .map(|s| s.prices.into_iter().map(|(n, p)| (n, p.div)).collect())
            .unwrap_or_default(),
    }
}

#[derive(Serialize)]
struct StashView {
    #[serde(flatten)]
    read: stash::StashRead,
    /// Base64 PNG per item, in the same order.
    thumbs: Vec<String>,
}

/// Reads a stash screenshot (base64). The picture itself is never stored or sent anywhere.
#[tauri::command]
async fn read_stash(app: AppHandle, image: String) -> Result<StashView, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let bytes = STANDARD.decode(image).map_err(err)?;
    let paths = app.state::<AppState>().paths.clone();
    let read = stash::read(&paths, bytes).await.map_err(err)?;
    Ok(StashView { thumbs: read.items.iter().map(|i| STANDARD.encode(&i.thumb)).collect(), read })
}

#[derive(Deserialize)]
struct WealthRow {
    name: String,
    qty: u32,
    /// Slot picture to remember under this name, when the player corrected it.
    learn: Option<String>,
}

#[tauri::command]
fn save_wealth(app: AppHandle, rows: Vec<WealthRow>) -> Result<WealthRecord, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let paths = &app.state::<AppState>().paths;
    let snap = ninja::load_latest_snapshot(&paths.snapshots_dir()).ok_or("no prices yet: run a sync first")?;
    let counts: Vec<(String, u32)> = rows.iter().map(|r| (r.name.clone(), r.qty)).collect();
    let rec = wealth::save(paths, &counts, &snap).map_err(err)?;
    for r in &rows {
        if let Some(png) = r.learn.as_ref().and_then(|b| STANDARD.decode(b).ok()) {
            let _ = stash::learn(paths, r.name.trim(), &png);
        }
    }
    Ok(rec)
}

#[tauri::command]
fn remove_wealth(app: AppHandle, at: DateTime<Utc>) -> Result<bool, String> {
    wealth::remove(&app.state::<AppState>().paths, at).map_err(err)
}

#[derive(Serialize)]
struct UpstreamInfo {
    pinned: Option<String>,
    latest: Option<String>,
    notes: Option<String>,
}

#[tauri::command]
async fn upstream_check(app: AppHandle) -> Result<UpstreamInfo, String> {
    let st = app.state::<AppState>();
    let rel = upstream::latest_release().await.map_err(err)?;
    st.status.lock().unwrap().latest_upstream = Some(rel.tag_name.clone());
    Ok(UpstreamInfo {
        pinned: UpstreamLock::load(&st.paths).map_err(err)?.map(|l| l.tag),
        latest: Some(rel.tag_name),
        notes: rel.body.map(|b| b.chars().take(4000).collect()),
    })
}

#[tauri::command]
async fn upstream_update(app: AppHandle) -> Result<UpstreamLock, String> {
    let st = app.state::<AppState>();
    let cfg = st.load_config()?;
    let tag = upstream::latest_release().await.map_err(err)?.tag_name;
    let style = upstream::resolve_style(&cfg.upstream_style, &cfg.filter_dir().map_err(err)?);
    upstream::download(&st.paths, &tag, &style).await.map_err(err)
}

#[tauri::command]
fn open_path(app: AppHandle, which: String) -> Result<(), String> {
    let st = app.state::<AppState>();
    if which == "custom" || which == "ssf_custom" {
        let cfg = st.load_config()?;
        let dir = cfg.filter_dir().map_err(err)?;
        let p = if which == "custom" {
            install::ensure_custom_rules(&dir, &cfg.output_prefix)
        } else {
            install::ensure_ssf_custom_rules(&dir, &cfg.output_prefix)
        }
        .map_err(err)?;
        let p = p.display().to_string();
        // .filter files often have no program set to open them; Notepad always works.
        return app
            .opener()
            .open_path(p.clone(), None::<&str>)
            .or_else(|_| app.opener().open_path(p, Some("notepad.exe")))
            .map_err(err);
    }
    let p = match which.as_str() {
        "filters" => st.load_config()?.filter_dir().map_err(err)?,
        "changelog" => st.paths.changelog(),
        _ => st.paths.root.clone(),
    };
    if which != "changelog" {
        let _ = std::fs::create_dir_all(&p);
    }
    app.opener().open_path(p.display().to_string(), None::<&str>).map_err(err)
}

/// Opens an item's PoE2DB page in the browser. The address is built here, so the
/// window can only ever open item pages.
#[tauri::command]
fn open_item(app: AppHandle, name: String) -> Result<(), String> {
    app.opener().open_url(pfs_core::links::poe2db(&name), None::<&str>).map_err(err)
}

// ---------- tray ----------

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let paused = app.state::<AppState>().config().paused;
    let status = MenuItem::with_id(app, "status", "Starting…", false, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "Refresh now", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open settings", true, None::<&str>)?;
    let folder = MenuItem::with_id(app, "folder", "Open filter folder", true, None::<&str>)?;
    let rollback_item = MenuItem::with_id(app, "rollback", "Roll back last sync", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "Pause syncing", true, paused, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &status,
            &PredefinedMenuItem::separator(app)?,
            &refresh,
            &open,
            &folder,
            &rollback_item,
            &pause,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("PoE2 Filter Sync")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "refresh" => {
                let a = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = run_sync(&a, false).await;
                });
            }
            "open" => show_main(app),
            "folder" => {
                if let Err(e) = open_path(app.clone(), "filters".into()) {
                    toast(app, "Can't open the filter folder", &e);
                }
            }
            "rollback" => match rollback(app.clone(), 1) {
                Ok(files) => toast(app, "Rolled back", &format!("Restored {} filter files from before the last sync.", files.len())),
                Err(e) => toast(app, "Rollback failed", &e),
            },
            "pause" => {
                let st = app.state::<AppState>();
                let saved = st.load_config().and_then(|mut cfg| {
                    cfg.paused = !cfg.paused;
                    save_config(app.clone(), cfg)
                });
                if let Err(e) = saved {
                    toast(app, "Couldn't change pause", &e);
                    // The menu ticks itself on click; put it back.
                    refresh_tray(app);
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    let st = app.state::<AppState>();
    *st.tray_status.lock().unwrap() = Some(status);
    *st.pause_item.lock().unwrap() = Some(pause);
    Ok(())
}

fn main() {
    let paths = Paths::from_env().expect("cannot locate %APPDATA%");
    let minimized = std::env::args().any(|a| a == "--minimized");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .manage(AppState::new(paths))
        .invoke_handler(tauri::generate_handler![
            get_state,
            item_art,
            save_config,
            list_leagues,
            sync_now,
            rollback,
            import_base,
            reset_base,
            set_pin,
            remove_pin,
            search_items,
            wealth_state,
            read_stash,
            save_wealth,
            remove_wealth,
            upstream_check,
            upstream_update,
            open_path,
            open_item
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let st = handle.state::<AppState>();
            let first_run = !st.paths.config().exists();
            if first_run {
                let cfg = Config::default();
                let _ = cfg.save(&st.paths);
                if cfg.start_at_login {
                    let _ = handle.autolaunch().enable();
                }
            }
            build_tray(&handle)?;
            if let Err(e) = st.load_config() {
                toast(&handle, "Settings file can't be read", &e);
            }
            if first_run || !minimized {
                show_main(&handle);
            }
            tauri::async_runtime::spawn(scheduler(handle.clone()));
            tauri::async_runtime::spawn(reload::watch(handle.clone()));
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running PoE2 Filter Sync");
}
