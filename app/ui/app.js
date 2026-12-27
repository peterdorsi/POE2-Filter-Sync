'use strict';

const T = window.__TAURI__;
const invoke = (cmd, args) => T.core.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
const LADDER = ['s', 'a', 'b', 'c', 'd', 'e'];
// NeverSink's unique tiers sit on the same ladder: t1 = S, t2 = A, t3 = B, hideable = C.
const ALIAS = { t1: 's', t2: 'a', t3: 'b', hideable: 'c' };
const rank = (t) => LADDER.indexOf(ALIAS[t] || t);

let state = null;
let leagues = null;
let lastReport = null;

// ---------- helpers ----------
function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}
function tierChip(t) {
  const k = ALIAS[t] || t;
  const cls = LADDER.includes(k) ? k : 'new';
  const label = t === 'hideable' ? 'hide' : t;
  return `<span class="tier ${cls}">${esc(label || '?')}</span>`;
}
function when(iso) {
  if (!iso) return '—';
  const d = new Date(iso);
  const today = new Date();
  const sameDay = d.toDateString() === today.toDateString();
  const time = d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  return sameDay ? time : `${d.toLocaleDateString([], { month: 'short', day: 'numeric' })} ${time}`;
}
function ago(iso) {
  if (!iso) return '';
  const mins = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
  if (mins < 1) return 'just now';
  if (mins < 60) return `${mins} min ago`;
  const h = Math.round(mins / 60);
  return h < 48 ? `${h} h ago` : `${Math.round(h / 24)} days ago`;
}
function until(iso) {
  if (!iso) return '';
  const mins = Math.round((new Date(iso).getTime() - Date.now()) / 60000);
  if (mins <= 0) return 'due now';
  return mins < 60 ? `in ${mins} min` : `in ${(mins / 60).toFixed(1)} h`;
}
// ---------- prices ----------
// Prices are stored in divines and shown in the unit picked in the header.
const UNITS = ['div', 'ex', 'chaos'];
let unit = localStorage.getItem('unit');
if (!UNITS.includes(unit)) unit = 'div';

// One decimal is plenty; only prices too small for that keep their first digit.
function round(n) {
  if (n >= 99.95) return Math.round(n).toLocaleString('en-US');
  if (n >= 0.095 || n === 0) return n.toFixed(1);
  return n >= 0.001 ? String(+n.toPrecision(1)) : '<0.001';
}
// `rates` are those of the sync the price is from; the latest ones stand in when it has none.
function inUnit(div, u, rates) {
  const r = rates || state?.rates;
  return u === 'div' ? div : r ? div * r[u] : null;
}
function price(div, rates) {
  if (div == null) return '—';
  const v = inUnit(div, unit, rates);
  return v == null ? `${round(div)} div` : `${round(v)} ${unit}`;
}
// Tooltip with the price in every unit.
function allUnits(div, rates) {
  if (div == null) return '';
  return UNITS.map((u) => [inUnit(div, u, rates), u]).filter(([v]) => v != null).map(([v, u]) => `${round(v)} ${u}`).join(' · ');
}
// Summaries are saved as text with prices like "0.62 div" or "5.9 → 9.9 div".
function pricesInText(text, rates) {
  return text.replace(/([\d.]+)(?: → ([\d.]+))? div\b/g, (_, a, b) =>
    b ? `${price(+a, rates).replace(/ \S+$/, '')} → ${price(+b, rates)}` : price(+a, rates));
}
let toastTimer;
function notify(msg, ms = 3500) {
  const t = $('toast');
  t.textContent = msg;
  t.classList.remove('hidden');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.add('hidden'), ms);
}
async function busy(btn, fn) {
  const label = btn.textContent;
  btn.disabled = true;
  try { return await fn(); }
  catch (e) { notify(String(e), 7000); throw e; }
  finally { btn.disabled = false; btn.textContent = label; }
}

// ---------- item art and group icons ----------
const SVG = (d) => `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d}</svg>`;
const GLYPH = {
  coin: SVG('<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="4"/>'),
  flask: SVG('<path d="M9 3h6M10 3v6l-5 9a2 2 0 0 0 2 3h10a2 2 0 0 0 2-3l-5-9V3"/><path d="M7.5 15h9"/>'),
  drop: SVG('<path d="M12 3s6 6.5 6 11a6 6 0 0 1-12 0c0-4.5 6-11 6-11z"/>'),
  spark: SVG('<path d="M12 3v4M12 17v4M3 12h4M17 12h4M6 6l2.5 2.5M15.5 15.5 18 18M18 6l-2.5 2.5M8.5 15.5 6 18"/>'),
  eye: SVG('<path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6S2 12 2 12z"/><circle cx="12" cy="12" r="2.5"/>'),
  shard: SVG('<path d="M12 3 4 10l8 11 8-11z"/><path d="M4 10h16"/>'),
  gem: SVG('<path d="M6 4h12l3 5-9 11L3 9z"/><path d="M3 9h18M9 4l3 16 3-16"/>'),
  hex: SVG('<path d="M12 3l7.5 4.5v9L12 21l-7.5-4.5v-9z"/>'),
  hammer: SVG('<path d="M14 4l6 6-3 3-6-6zM11 7l-8 8 3 3 8-8"/>'),
  crown: SVG('<path d="M4 18h16M4 18 3 7l5 4 4-6 4 6 5-4-1 11"/>'),
  dot: SVG('<circle cx="12" cy="12" r="3"/>'),
};
const GROUPS = {
  'currency': ['Currency', 'coin'],
  'currency->catalysts': ['Catalysts', 'flask'],
  'currency->emotions': ['Emotions', 'drop'],
  'currency->essence': ['Essences', 'spark'],
  'currency->omen': ['Omens', 'eye'],
  'fragments->generic': ['Fragments', 'shard'],
  'gems->lineage': ['Lineage gems', 'gem'],
  'sockets->general': ['Socketables', 'hex'],
  'xenotiering': ['League crafting', 'hammer'],
  'uniques': ['Uniques', 'crown'],
};
const groupOf = (ty) => GROUPS[ty] || [ty, 'dot'];
// A name that opens the item's PoE2DB page.
function itemLink(name) {
  return `<button type="button" class="link" data-item="${esc(name)}" title="Open ${esc(name)} on PoE2DB">${esc(name)}</button>`;
}
document.addEventListener('click', (ev) => {
  const b = ev.target.closest('[data-item]');
  if (b) invoke('open_item', { name: b.dataset.item }).catch((e) => notify(String(e)));
});
// Item cell: the group glyph until the item's art has loaded (or if it has none).
function itemCell(ty, name, extra = '') {
  return `<span class="item"><span class="icon" data-art="${esc(ty + '|' + name)}">${GLYPH[groupOf(ty)[1]]}</span><span>${itemLink(name)}${extra}</span></span>`;
}
function groupCell(ty) {
  const [label, g] = groupOf(ty);
  return `<span class="grp" title="${esc(ty)}">${GLYPH[g]}${esc(label)}</span>`;
}
const artCache = new Map(); // "ty|name" -> data URL, or '' when there is none
async function hydrateArt(root = document) {
  const slots = [...root.querySelectorAll('.icon[data-art]')];
  const paint = () => slots.forEach((el) => {
    const url = artCache.get(el.dataset.art);
    if (url) { el.innerHTML = `<img src="${url}" alt="">`; el.classList.add('art'); el.removeAttribute('data-art'); }
  });
  paint();
  const want = [...new Set(slots.map((el) => el.dataset.art).filter((k) => k && !artCache.has(k)))];
  for (let i = 0; i < want.length; i += 25) {
    const batch = want.slice(i, i + 25);
    const items = batch.map((k) => { const j = k.indexOf('|'); return { ty: k.slice(0, j), name: k.slice(j + 1) }; });
    let got = {};
    try { got = await invoke('item_art', { items }); } catch { /* keep glyphs */ }
    batch.forEach((k) => artCache.set(k, got[k] || ''));
    paint();
  }
}

function summaryBox(s, rates, withHeadline = true) {
  if (!s || (!withHeadline && !s.lines.length)) return '';
  const rows = s.lines.map((l) => `<div><dt>${esc(l.label)}</dt><dd>${esc(pricesInText(l.text, rates))}</dd></div>`).join('');
  return `<div class="summary">${withHeadline ? `<strong>${esc(s.headline)}</strong>` : ''}${rows ? `<dl>${rows}</dl>` : ''}</div>`;
}

function movesTable(moves, rates) {
  if (!moves || !moves.length) return '<div class="empty">No tier changes.</div>';
  const rows = moves.map((m) => {
    const dir = rank(m.to) < rank(m.from) || m.from === 'new' ? 'up' : 'down';
    return `<tr><td class="name">${itemCell(m.ty, m.name)}</td><td class="muted">${groupCell(m.ty)}</td>
      <td>${tierChip(m.from)}<span class="arrow ${dir}">→</span>${tierChip(m.to)}</td>
      <td class="num" title="${allUnits(m.div, rates)}">${price(m.div, rates)}</td>
      <td class="muted">${esc(m.reason)}</td></tr>`;
  });
  return `<div class="table-wrap"><table class="list"><thead><tr><th>Item</th><th>Group</th><th>Tier</th><th class="num">Price</th><th>Why</th></tr></thead><tbody>${rows.join('')}</tbody></table></div>`;
}

// ---------- tabs ----------
document.querySelectorAll('#tabs button').forEach((b) => {
  b.addEventListener('click', () => {
    document.querySelectorAll('#tabs button').forEach((x) => x.classList.toggle('active', x === b));
    document.querySelectorAll('.tab').forEach((x) => x.classList.toggle('active', x.id === `tab-${b.dataset.tab}`));
    if (b.dataset.tab === 'pins') searchItems();
    if (b.dataset.tab === 'wealth') loadWealth().catch((e) => notify(String(e), 7000));
    if (b.dataset.tab === 'settings' && !leagues) loadLeagues();
  });
});

// ---------- load / render ----------
async function load() {
  state = await invoke('get_state');
  renderAll();
}

function renderUnits() {
  document.querySelectorAll('#unitSwitch button').forEach((b) => {
    const u = b.dataset.unit;
    b.disabled = u !== 'div' && !state.rates;
    b.setAttribute('aria-pressed', u === (state.rates ? unit : 'div'));
    b.title = state.rates && u !== 'div' ? `1 div = ${round(state.rates[u])} ${u} (poe.ninja)` : '';
  });
}

function renderAll() {
  renderConfigError();
  renderUnits();
  renderStatus(state.status, state.status_line);
  renderOverview();
  renderSettings();
  renderThresholds();
  renderPins();
  renderBases();
  renderHistory();
}

// While config.toml can't be read the forms show defaults, so nothing on them
// can be saved. Only renderAll() turns saving back on, with the form refilled.
function renderConfigError() {
  const e = state.config_error;
  $('configError').textContent = e ? `${e}\n\nUntil then the settings shown are the defaults, and they can't be saved.` : '';
  $('configError').classList.toggle('hidden', !e);
  [document.querySelector('#settingsForm button[type="submit"]'), $('btnThrSave'), $('btnThrReset'), $('ovPaused')]
    .forEach((x) => { x.disabled = !!e; });
}

// Takes a new state, redrawing the forms only when the settings file broke or was fixed.
function takeState(s) {
  const changed = s.config_error !== state.config_error;
  state = s;
  if (changed) renderAll();
}

window.addEventListener('focus', () => state && invoke('get_state').then(takeState));

function renderStatus(s, line) {
  $('statusLine').textContent = line || '';
  $('btnSync').disabled = !!s.syncing;
  $('btnSync').textContent = s.syncing ? 'Syncing…' : 'Refresh now';
  $('ovLast').textContent = s.last_ok_at ? when(s.last_ok_at) : 'Never';
  $('ovLastSub').textContent = s.last_ok_at ? `${ago(s.last_ok_at)} · ${s.last_moves} changes` : '';
  $('ovNext').textContent = s.paused ? 'Paused' : when(s.next_at);
  $('ovNextSub').textContent = s.paused ? '' : until(s.next_at);
  $('ovLeague').textContent = s.league || '—';
  $('ovPaused').checked = !!s.paused;
  const err = $('ovError');
  if (s.last_error) { err.textContent = `Last sync failed: ${s.last_error}`; err.classList.remove('hidden'); }
  else err.classList.add('hidden');
}

function renderOverview() {
  const c = state.config;
  $('ovLeagueSub').textContent = c.league === 'auto' ? 'auto' : 'fixed in settings';
  const up = state.upstream;
  $('ovUpstream').textContent = up ? up.tag : 'Not downloaded';
  const latest = state.status.latest_upstream;
  $('ovUpstreamSub').textContent = up ? `${up.style}${latest && latest !== up.tag ? ` · ${latest} available` : ''}` : 'downloads on first sync';
  $('ovPrefix').textContent = `${c.output_prefix}_<n>_<Strictness>.filter`;
  if (lastReport) {
    $('ovMovesTitle').textContent = lastReport.dry_run ? `Preview: ${lastReport.moves.length} changes (not written)` : `Latest sync: ${lastReport.moves.length} changes`;
    $('ovWarnings').innerHTML = (lastReport.warnings || []).map((w) => `<div class="warn">⚠ ${esc(w)}</div>`).join('');
    $('ovSummary').innerHTML = summaryBox(lastReport.summary, lastReport.rates);
    $('ovMoves').innerHTML = movesTable(lastReport.moves, lastReport.rates);
  } else {
    const last = state.history.find((h) => h.ok);
    $('ovMovesTitle').textContent = last ? `Latest sync: ${last.moves.length} changes` : 'Latest tier changes';
    $('ovWarnings').innerHTML = last ? (last.warnings || []).map((w) => `<div class="warn">⚠ ${esc(w)}</div>`).join('') : '';
    $('ovSummary').innerHTML = last ? summaryBox(last.summary, last.rates) : '';
    $('ovMoves').innerHTML = last ? movesTable(last.moves, last.rates) : '<div class="empty">No sync yet. Press “Refresh now”, or “Preview changes” to see what would change without touching your filters.</div>';
  }
  hydrateArt($('ovMoves'));
}

function renderSettings() {
  const c = state.config;
  fillLeagueSelect();
  $('sInterval').value = c.interval_hours;
  $('sStrictness').innerHTML = state.strictness_names.map((n, i) =>
    `<label class="check"><input type="checkbox" data-n="${i}" ${c.strictness.includes(i) ? 'checked' : ''}> ${i} · ${esc(n)}</label>`).join('');
  $('sAutostart').checked = c.start_at_login;
  $('sComments').checked = c.price_comments;
  $('sStacks').checked = c.stack_tiers;
  $('sReloadKey').value = c.reload_hotkey || '';
  $('sCustom').checked = c.custom_rules;
  $('sCustomName').textContent = `${c.output_prefix}_custom.filter`;
  $('sSsf').checked = c.ssf.enabled;
  $('sSsfName').textContent = `${c.output_prefix}_SSF.filter`;
  const builds = [...new Set([...state.ssf_builds, c.ssf.build])].filter(Boolean);
  $('sSsfBuild').innerHTML = builds.map((b) => `<option value="${esc(b)}">${esc(b)}</option>`).join('') + '<option value="">None (core rules only)</option>';
  $('sSsfBuild').value = c.ssf.build;
  $('sSsfBase').innerHTML = state.strictness_names.map((n, i) => `<option value="${i}">${i} · ${esc(n)}</option>`).join('');
  $('sSsfBase').value = String(c.ssf.base_strictness);
  $('tHigh').checked = c.toasts.high_tier;
  $('tUpdated').checked = c.toasts.updated;
  $('tFailure').checked = c.toasts.failure;
  $('tUpstream').checked = c.toasts.upstream;
  $('sFilterDir').value = c.filter_dir;
  $('sFilterDir').placeholder = state.filter_dir;
  $('sPrefix').value = c.output_prefix;
  $('sStyle').value = c.upstream_style;
  $('sBackups').value = c.keep_backups;
  $('aVolume').value = c.min_volume;
  $('aListings').value = c.min_listings;
  $('aMargin').value = Math.round(c.hysteresis_margin * 100);
  $('aRuns').value = c.hysteresis_runs;
  $('aStep').value = c.max_step;
  $('aBelow').value = c.max_below_upstream;
  $('aLeagueStart').value = c.league_start_hours;
}

function fillLeagueSelect() {
  const c = state.config;
  const sel = $('sLeague');
  const names = leagues ? leagues.leagues : [];
  const opts = [`<option value="auto">Auto${leagues ? ` (now: ${esc(leagues.auto)})` : ''}</option>`]
    .concat(names.map((n) => `<option value="${esc(n)}">${esc(n)}</option>`));
  if (c.league !== 'auto' && !names.includes(c.league)) opts.push(`<option value="${esc(c.league)}">${esc(c.league)}</option>`);
  sel.innerHTML = opts.join('');
  sel.value = c.league;
}

async function loadLeagues() {
  try {
    leagues = await invoke('list_leagues');
    fillLeagueSelect();
  } catch (e) {
    $('sLeagueHint').textContent = `Could not load leagues: ${e}`;
  }
}

$('settingsForm').addEventListener('submit', async (ev) => {
  ev.preventDefault();
  const c = structuredClone(state.config);
  c.league = $('sLeague').value;
  c.interval_hours = Math.max(1, parseFloat($('sInterval').value) || 3);
  c.strictness = [...$('sStrictness').querySelectorAll('input:checked')].map((x) => +x.dataset.n);
  c.start_at_login = $('sAutostart').checked;
  c.price_comments = $('sComments').checked;
  c.stack_tiers = $('sStacks').checked;
  c.reload_hotkey = $('sReloadKey').value.trim();
  c.custom_rules = $('sCustom').checked;
  c.ssf = { enabled: $('sSsf').checked, base_strictness: +$('sSsfBase').value, build: $('sSsfBuild').value };
  c.toasts = { high_tier: $('tHigh').checked, updated: $('tUpdated').checked, failure: $('tFailure').checked, upstream: $('tUpstream').checked };
  c.filter_dir = $('sFilterDir').value.trim();
  c.output_prefix = $('sPrefix').value.trim() || 'PFS';
  c.upstream_style = $('sStyle').value;
  c.keep_backups = Math.max(1, parseInt($('sBackups').value) || 20);
  c.min_volume = Math.max(0, parseFloat($('aVolume').value) || 0);
  c.min_listings = Math.max(0, parseInt($('aListings').value, 10) || 0);
  c.hysteresis_margin = Math.max(0, (parseFloat($('aMargin').value) || 0) / 100);
  c.hysteresis_runs = Math.max(1, parseInt($('aRuns').value) || 1);
  c.max_step = Math.max(1, parseInt($('aStep').value) || 1);
  c.max_below_upstream = Math.max(0, parseInt($('aBelow').value) || 0);
  c.league_start_hours = Math.max(0, parseFloat($('aLeagueStart').value) || 0);
  if (!c.strictness.length) { notify('Pick at least one strictness level.'); return; }
  try {
    await invoke('save_config', { config: c });
    $('settingsSaved').textContent = 'Saved.';
    setTimeout(() => ($('settingsSaved').textContent = ''), 2500);
    await load();
  } catch (e) { notify(String(e), 7000); }
});

// ---------- thresholds ----------
function renderThresholds() {
  const c = state.config;
  const tiers = ['s', 'a', 'b', 'c', 'd'];
  const head = `<thead><tr><th>Group</th>${tiers.map((t) => `<th>${tierChip(t)}</th>`).join('')}</tr></thead>`;
  const defRow = `<tr><td><b>Default</b></td>${tiers.map((t) => `<td><input type="number" step="any" min="0" data-ty="" data-t="${t}" value="${c.thresholds[t] ?? ''}"></td>`).join('')}</tr>`;
  const rows = state.managed_types.map((ty) => {
    const o = c.thresholds_by_type[ty] || {};
    const d = (state.type_defaults || {})[ty] || c.thresholds;
    return `<tr><td>${esc(ty)}</td>${tiers.map((t) => `<td><input type="number" step="any" min="0" data-ty="${esc(ty)}" data-t="${t}" value="${o[t] ?? ''}" placeholder="${d[t] ?? ''}"></td>`).join('')}</tr>`;
  });
  $('thrTable').innerHTML = head + '<tbody>' + defRow + rows.join('') + '</tbody>';
}

$('btnThrSave').addEventListener('click', async () => {
  const c = structuredClone(state.config);
  c.thresholds = {};
  c.thresholds_by_type = {};
  let bad = false;
  $('thrTable').querySelectorAll('input').forEach((inp) => {
    const v = inp.value.trim();
    if (v === '') { if (!inp.dataset.ty) bad = true; return; }
    const num = parseFloat(v);
    if (!(num >= 0)) { bad = true; return; }
    if (!inp.dataset.ty) c.thresholds[inp.dataset.t] = num;
    else (c.thresholds_by_type[inp.dataset.ty] ||= {})[inp.dataset.t] = num;
  });
  if (bad) { notify('Every default threshold needs a number ≥ 0.'); return; }
  const order = ['s', 'a', 'b', 'c', 'd'].map((t) => c.thresholds[t]);
  if (order.some((v, i) => i && v > order[i - 1])) { notify('Default thresholds must go down from S to D.'); return; }
  await invoke('save_config', { config: c });
  notify('Thresholds saved. They apply from the next sync.');
  await load();
});

$('btnThrReset').addEventListener('click', async () => {
  const c = structuredClone(state.config);
  c.thresholds = structuredClone(state.defaults.thresholds);
  c.thresholds_by_type = {};
  await invoke('save_config', { config: c });
  notify('Thresholds reset to defaults.');
  await load();
});

// ---------- pins ----------
let searchTimer;
$('pinSearch').addEventListener('input', () => { clearTimeout(searchTimer); searchTimer = setTimeout(searchItems, 200); });

async function searchItems() {
  const rows = await invoke('search_items', { query: $('pinSearch').value.trim() });
  if (!rows.length) {
    $('itemTable').innerHTML = '<tbody><tr><td class="empty">No items yet. Run a sync first, or try another search.</td></tr></tbody>';
    return;
  }
  $('itemTable').innerHTML = `<thead><tr><th>Item</th><th>Group</th><th>Tier</th><th class="num">Price</th><th class="num">Volume</th><th>Pin</th></tr></thead><tbody>` +
    rows.map((r) => `<tr><td class="name">${itemCell(r.ty, r.name, r.source ? ` <span class="muted small">(${itemLink(r.source)})</span>` : '')}</td><td class="muted">${groupCell(r.ty)}</td><td>${tierChip(r.tier)}</td>
      <td class="num" title="${allUnits(r.div)}">${price(r.div)}</td><td class="num">${r.listings != null ? `${r.listings} listed` : price(r.volume)}</td>
      <td><select data-name="${esc(r.name)}" class="pinSel"><option value="">—</option>${LADDER.map((t) => `<option value="${t}" ${r.pinned === t ? 'selected' : ''}>${t.toUpperCase()}</option>`).join('')}</select></td></tr>`).join('') + '</tbody>';
  hydrateArt($('itemTable'));
  $('itemTable').querySelectorAll('.pinSel').forEach((sel) => sel.addEventListener('change', async () => {
    const name = sel.dataset.name;
    if (sel.value) await invoke('set_pin', { name, tier: sel.value });
    else await invoke('remove_pin', { name });
    notify(sel.value ? `Pinned ${name} to ${sel.value.toUpperCase()}` : `Unpinned ${name}`);
    state = await invoke('get_state');
    renderPins();
  }));
}

function renderPins() {
  const pins = Object.entries(state.pins);
  const derived = Object.keys(state.derived_pins).length;
  $('pinList').innerHTML = (pins.length
    ? pins.map(([n, t]) => `<span class="pin">${itemLink(n)} ${tierChip(t)}<button class="ghost small" data-unpin="${esc(n)}" title="Remove pin">✕</button></span>`).join('')
    : '<div class="muted">No pins. Pick a tier in the Pin column above.</div>') +
    (derived ? `<p class="muted small">${derived} more pins come from FilterBlade imports (see Bases).</p>` : '');
  $('pinList').querySelectorAll('[data-unpin]').forEach((b) => b.addEventListener('click', async () => {
    await invoke('remove_pin', { name: b.dataset.unpin });
    state = await invoke('get_state');
    renderPins();
    if ($('tab-pins').classList.contains('active')) searchItems();
  }));
}

// ---------- bases ----------
function renderBases() {
  const up = state.upstream;
  const latest = state.status.latest_upstream;
  $('upInfo').innerHTML = up
    ? `Pinned: <b>NeverSink ${esc(up.tag)}</b> · style ${esc(up.style)} · ${up.source === 'local' ? 'from your local files' : 'from GitHub'}${up.fetched_at ? ` · fetched ${esc(when(up.fetched_at))}` : ''}${latest ? ` · latest release ${esc(latest)}${latest === up.tag ? ' (up to date)' : ''}` : ''}`
    : 'No NeverSink release downloaded yet; the first sync downloads the latest one.';
  const rows = state.strictness_names.map((name, n) => {
    const b = state.bases.active[String(n)];
    const used = state.config.strictness.includes(n);
    const src = b
      ? `FilterBlade · NeverSink ${esc(b.version)}<div class="muted small">imported ${esc(when(b.imported_at))}${b.derived_pins ? ` · ${b.derived_pins} pins` : ''}</div>`
      : `NeverSink ${up ? esc(up.tag) : 'upstream'}`;
    return `<tr><td>${n} · ${esc(name)}${used ? '' : ' <span class="muted small">(not generated)</span>'}</td><td class="name">${src}</td>
      <td><div class="row gap"><button class="ghost small" data-import="${n}">Import FilterBlade…</button>${b ? `<button class="ghost small danger" data-reset="${n}">Use NeverSink</button>` : ''}</div></td></tr>`;
  });
  $('baseTable').innerHTML = `<thead><tr><th>Strictness</th><th>Base</th><th></th></tr></thead><tbody>${rows.join('')}</tbody>`;
  $('baseTable').querySelectorAll('[data-import]').forEach((b) => b.addEventListener('click', () => importBase(b, +b.dataset.import)));
  $('baseTable').querySelectorAll('[data-reset]').forEach((b) => b.addEventListener('click', async () => {
    await invoke('reset_base', { strictness: +b.dataset.reset });
    notify('Back to the NeverSink base. Applies from the next sync.');
    await load();
  }));
}

async function importBase(btn, n) {
  await busy(btn, async () => {
    btn.textContent = 'Importing…';
    const r = await invoke('import_base', { strictness: null, keepPins: $('keepPins').checked });
    if (!r) return;
    const mismatch = r.strictness !== n ? `<div class="warn">⚠ The file is a strictness ${r.strictness} filter, so it was imported for ${r.strictness}, not ${n}.</div>` : '';
    $('importReport').innerHTML = `<div class="card" style="margin-top:12px">
      <b>Imported strictness ${r.strictness}</b> (NeverSink ${esc(r.version)})${r.unchanged ? ' — same file as before' : ''}<br>
      ${Object.keys(r.candidates).length} tier differences vs NeverSink, ${Object.keys(r.derived_pins).length} kept as pins.
      ${mismatch}${r.warnings.map((w) => `<div class="warn">⚠ ${esc(w)}</div>`).join('')}</div>`;
    await load();
  }).catch(() => {});
}

$('btnUpCheck').addEventListener('click', (e) => busy(e.target, async () => {
  const r = await invoke('upstream_check');
  notify(r.latest === r.pinned ? `Up to date (NeverSink ${r.latest}).` : `NeverSink ${r.latest} is available (you have ${r.pinned || 'none'}).`);
  await load();
}).catch(() => {}));

$('btnUpUpdate').addEventListener('click', (e) => busy(e.target, async () => {
  e.target.textContent = 'Downloading…';
  const l = await invoke('upstream_update');
  const fb = Object.keys(state.bases.active).length;
  notify(`Now on NeverSink ${l.tag}.${fb ? ' Re-export your FilterBlade bases to pick up the new version.' : ''}`, 6000);
  await load();
}).catch(() => {}));

// ---------- history ----------
function renderHistory() {
  if (!state.history.length) { $('historyList').innerHTML = '<div class="empty">No syncs yet.</div>'; return; }
  $('historyList').innerHTML = state.history.map((h) => `<details class="hist"><summary>
      <span class="badge ${h.ok ? 'ok' : 'fail'}">${h.ok ? 'OK' : 'FAILED'}</span>${esc(when(h.at))} · ${h.ok ? `${esc(h.league)} · ${esc(h.summary.headline)}` : esc(h.error)}</summary>
      ${(h.warnings || []).map((w) => `<div class="warn">⚠ ${esc(w)}</div>`).join('')}${h.ok ? summaryBox(h.summary, h.rates, false) + movesTable(h.moves, h.rates) : ''}</details>`).join('');
  // Art loads when a sync's details are opened.
  $('historyList').querySelectorAll('details').forEach((d) => d.addEventListener('toggle', () => { if (d.open) hydrateArt(d); }));
}

// ---------- wealth ----------
let wealth = null; // { history, prices }
let stash = null;  // the screenshot being checked: { rows, league, warnings }

async function loadWealth() {
  wealth = await invoke('wealth_state');
  $('itemNames').innerHTML = Object.keys(wealth.prices).map((n) => `<option value="${esc(n)}">`).join('');
  renderWealth();
}

async function readStash(file) {
  const status = $('stashStatus');
  $('btnStash').disabled = true;
  status.className = 'small muted';
  status.textContent = 'Reading… The first time, this also downloads item pictures and can take a minute.';
  try {
    const url = await new Promise((ok, no) => {
      const r = new FileReader();
      r.onload = () => ok(r.result);
      r.onerror = () => no(r.error);
      r.readAsDataURL(file);
    });
    const [read] = await Promise.all([invoke('read_stash', { image: url.slice(url.indexOf(',') + 1) }), loadWealth()]);
    stash = {
      league: read.league,
      warnings: read.warnings,
      rows: read.items.map((it, i) => ({
        thumb: read.thumbs[i], name: it.name || '', read: it.name || '', qty: it.qty,
        // Slots that need a look: 'name', 'qty', both or neither.
        check: [!it.name_sure && 'name', !it.qty_sure && 'qty'].filter(Boolean),
      })),
    };
    // Uncertain slots first, then by value.
    stash.rows.sort((a, b) => b.check.length - a.check.length || rowValue(b) - rowValue(a));
    status.textContent = '';
    renderStash();
  } catch (e) {
    status.className = 'warn';
    status.textContent = String(e);
  } finally {
    $('btnStash').disabled = false;
  }
}

const rowPrice = (r) => wealth.prices[r.name.trim()] ?? null;
const rowValue = (r) => (rowPrice(r) || 0) * r.qty;

function renderStash() {
  $('stashReview').classList.toggle('hidden', !stash);
  if (!stash) return;
  $('stashWarn').innerHTML = stash.warnings.map((w) => `<div class="warn">⚠ ${esc(w)}</div>`).join('');
  $('stashTable').innerHTML = '<thead><tr><th></th><th>Item</th><th class="num">Count</th><th class="num">Each</th><th class="num">Total</th><th></th></tr></thead><tbody>' +
    stash.rows.map((r, i) => `<tr data-row="${i}"><td><img class="slot" src="data:image/png;base64,${r.thumb}" alt=""></td>
      <td class="name"><input type="text" list="itemNames" data-f="name" value="${esc(r.name)}" placeholder="Unknown item" aria-label="Item"></td>
      <td class="num"><input type="number" min="0" step="1" data-f="qty" value="${r.qty}" aria-label="Count"></td>
      <td class="num" data-c="each"></td><td class="num" data-c="total"></td><td data-c="check" class="warn"></td></tr>`).join('') + '</tbody>';
  updateStash();
}

// Prices, totals and flags; leaves the inputs alone so typing isn't interrupted.
function updateStash() {
  if (!stash) return;
  $('stashTable').querySelectorAll('[data-row]').forEach((tr) => {
    const r = stash.rows[+tr.dataset.row];
    const p = rowPrice(r);
    const cell = (c) => tr.querySelector(`[data-c="${c}"]`);
    cell('each').textContent = price(p);
    cell('each').title = allUnits(p);
    cell('total').textContent = p == null ? '—' : price(p * r.qty);
    cell('check').innerHTML = r.check.length
      ? `⚠ ${r.name.trim() ? `check ${r.check.map((c) => (c === 'qty' ? 'count' : c)).join(' and ')} <button class="ghost small" data-ok>Looks right</button>` : 'type its name'}`
      : p == null && r.name.trim() ? 'no price' : '';
  });
  const total = stash.rows.reduce((s, r) => s + rowValue(r), 0);
  const left = stash.rows.filter((r) => r.check.length).length;
  $('stashTotal').textContent = price(total);
  $('stashTotal').title = allUnits(total);
  $('stashNote').textContent = `${stash.rows.length} items · ${stash.league}${left ? ` · ${left} to check` : ''}`;
}

$('stashTable').addEventListener('input', (ev) => {
  const tr = ev.target.closest('[data-row]');
  if (!tr) return;
  const r = stash.rows[+tr.dataset.row];
  const f = ev.target.dataset.f;
  r[f] = f === 'qty' ? Math.max(0, parseInt(ev.target.value, 10) || 0) : ev.target.value;
  r.edited = { ...r.edited, [f]: true };
  updateStash();
});
// A flag goes away once the field is changed, or with its "Looks right" button.
$('stashTable').addEventListener('focusout', (ev) => {
  const tr = ev.target.closest('[data-row]');
  if (!tr || !stash) return;
  const r = stash.rows[+tr.dataset.row];
  if (!r.edited?.[ev.target.dataset.f] || (ev.target.dataset.f === 'name' && !r.name.trim())) return;
  r.check = r.check.filter((c) => c !== ev.target.dataset.f);
  updateStash();
});

$('stashTable').addEventListener('click', (ev) => {
  const b = ev.target.closest('[data-ok]');
  if (!b) return;
  stash.rows[+b.closest('[data-row]').dataset.row].check = [];
  updateStash();
});

$('btnStash').addEventListener('click', () => $('stashFile').click());
$('stashFile').addEventListener('change', () => {
  const f = $('stashFile').files[0];
  $('stashFile').value = '';
  if (f) readStash(f);
});
document.addEventListener('paste', (ev) => {
  if (!$('tab-wealth').classList.contains('active') || $('btnStash').disabled) return;
  const it = [...(ev.clipboardData?.items || [])].find((i) => i.type.startsWith('image/'));
  if (!it) return;
  ev.preventDefault();
  readStash(it.getAsFile());
});
$('btnStashDrop').addEventListener('click', () => { stash = null; renderStash(); });
$('btnStashSave').addEventListener('click', (e) => busy(e.target, async () => {
  const left = stash.rows.filter((r) => r.check.length).length;
  if (left && !confirm(`${left} ${left === 1 ? 'slot is' : 'slots are'} still marked to check. Save anyway?`)) return;
  const rows = stash.rows.map((r) => ({
    name: r.name.trim() || 'Unknown item', qty: r.qty,
    learn: r.name.trim() && r.name.trim() !== r.read ? r.thumb : null,
  }));
  const rec = await invoke('save_wealth', { rows });
  stash = null;
  renderStash();
  notify(`Saved: ${price(rec.total_div, rec.rates)}.`);
  await loadWealth();
}).catch(() => {}));

function renderWealth() {
  if (!wealth) return;
  updateStash();
  const h = wealth.history;
  if (!h.length) {
    $('wealthNow').innerHTML = '';
    $('wealthChart').innerHTML = '';
    $('wealthList').innerHTML = '<div class="empty">Nothing saved yet.</div>';
    return;
  }
  const last = h[h.length - 1];
  // Compare within one league only.
  const same = h.filter((r) => r.league === last.league);
  const prev = same[same.length - 2];
  const diff = prev && last.total_div - prev.total_div;
  $('wealthNow').innerHTML = `<div><span class="big" title="${allUnits(last.total_div, last.rates)}">${price(last.total_div, last.rates)}</span>
    <span class="muted">${esc(when(last.at))} · ${esc(last.league)}</span>
    ${prev ? `<span class="${diff >= 0 ? 'up' : 'down'}">${diff >= 0 ? '▲' : '▼'} ${price(Math.abs(diff), last.rates)} since ${esc(when(prev.at))}</span>` : ''}</div>`;
  renderWealthChart(same);
  $('wealthList').innerHTML = [...h].reverse().map((r) => `<details class="hist"><summary>${esc(when(r.at))} · <b>${price(r.total_div, r.rates)}</b> <span class="muted">${esc(r.league)}</span></summary>
    <div class="table-wrap"><table class="list"><thead><tr><th>Item</th><th class="num">Count</th><th class="num">Each</th><th class="num">Total</th></tr></thead><tbody>${r.items.map((i) => `<tr><td class="name">${itemLink(i.name)}</td><td class="num">${i.qty}</td><td class="num">${price(i.div, r.rates)}</td><td class="num">${i.div == null ? '—' : price(i.div * i.qty, r.rates)}</td></tr>`).join('')}</tbody></table></div>
    <button class="ghost small danger" data-drop="${esc(r.at)}">Delete this entry</button></details>`).join('');
}
$('wealthList').addEventListener('click', async (ev) => {
  const b = ev.target.closest('[data-drop]');
  if (!b || !confirm('Delete this saved value? This can\'t be undone.')) return;
  try { await invoke('remove_wealth', { at: b.dataset.drop }); await loadWealth(); } catch (e) { notify(String(e), 7000); }
});

// One line, zero-based, in the unit picked in the header. The list below holds the same numbers.
function renderWealthChart(recs) {
  const box = $('wealthChart');
  if (recs.length < 2) { box.innerHTML = '<p class="muted small">Save another screenshot later to see the trend.</p>'; return; }
  const W = 900, H = 200, L = 58, R = 74, T = 14, B = 24;
  const u = recs.every((r) => inUnit(r.total_div, unit, r.rates) != null) ? unit : 'div';
  const pts = recs.map((r) => ({ r, t: new Date(r.at).getTime(), v: inUnit(r.total_div, u, r.rates) }));
  const max = Math.max(...pts.map((p) => p.v)) || 1;
  const raw = max / 3, mag = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw);
  const top = Math.ceil(max / step) * step;
  const t0 = pts[0].t, t1 = pts[pts.length - 1].t;
  const x = (t) => L + ((t - t0) / (t1 - t0 || 1)) * (W - L - R);
  const y = (v) => H - B - (v / top) * (H - T - B);
  const line = pts.map((p, i) => `${i ? 'L' : 'M'}${x(p.t).toFixed(1)} ${y(p.v).toFixed(1)}`).join('');
  const ticks = [];
  for (let v = 0; v <= top + step / 2; v += step) ticks.push(v);
  const day = (t) => new Date(t).toLocaleDateString([], { month: 'short', day: 'numeric' });
  const end = pts[pts.length - 1];
  box.innerHTML = `<svg viewBox="0 0 ${W} ${H}" role="img" tabindex="0" aria-label="Wealth over time in ${u}; the same values are listed below">
    ${ticks.map((v) => `<line class="gridline" x1="${L}" x2="${W - R}" y1="${y(v)}" y2="${y(v)}"/><text x="${L - 8}" y="${y(v) + 4}" text-anchor="end">${(+v.toPrecision(6)).toLocaleString('en-US')}</text>`).join('')}
    <text x="${L}" y="${H - 6}">${day(t0)}</text>${day(t0) === day(t1) ? '' : `<text x="${W - R}" y="${H - 6}" text-anchor="end">${day(t1)}</text>`}
    <path class="area" d="${line}L${x(t1).toFixed(1)} ${y(0)}L${x(t0).toFixed(1)} ${y(0)}Z"/><path class="line" d="${line}"/>
    <line class="cross hidden" y1="${T}" y2="${H - B}"/><circle class="dot" r="4.5" cx="${x(end.t)}" cy="${y(end.v)}"/>
    <text class="end" x="${x(end.t) + 10}" y="${y(end.v) + 4}">${round(end.v)} ${u}</text></svg><div class="tip hidden"></div>`;
  const svg = box.querySelector('svg'), tip = box.querySelector('.tip'), cross = box.querySelector('.cross'), dot = box.querySelector('.dot');
  let at = pts.length - 1;
  const show = (i) => {
    at = i;
    const p = pts[i], px = x(p.t);
    cross.setAttribute('x1', px); cross.setAttribute('x2', px); cross.classList.remove('hidden');
    dot.setAttribute('cx', px); dot.setAttribute('cy', y(p.v));
    tip.innerHTML = '<b></b><span></span>';
    tip.firstChild.textContent = `${round(p.v)} ${u}`;
    tip.lastChild.textContent = when(p.r.at);
    tip.classList.remove('hidden');
    tip.style.left = `${Math.min(85, Math.max(8, (px / W) * 100))}%`;
  };
  const hide = () => {
    cross.classList.add('hidden'); tip.classList.add('hidden'); at = pts.length - 1;
    dot.setAttribute('cx', x(end.t)); dot.setAttribute('cy', y(end.v));
  };
  svg.addEventListener('pointermove', (ev) => {
    const b = svg.getBoundingClientRect(), mx = ((ev.clientX - b.left) / b.width) * W;
    show(pts.reduce((n, p, i) => (Math.abs(x(p.t) - mx) < Math.abs(x(pts[n].t) - mx) ? i : n), 0));
  });
  svg.addEventListener('pointerleave', hide);
  svg.addEventListener('blur', hide);
  svg.addEventListener('focus', () => show(at));
  svg.addEventListener('keydown', (ev) => {
    const d = { ArrowLeft: -1, ArrowRight: 1 }[ev.key];
    if (d) { ev.preventDefault(); show(Math.min(pts.length - 1, Math.max(0, at + d))); }
  });
}

// ---------- actions ----------
$('unitSwitch').addEventListener('click', (ev) => {
  const b = ev.target.closest('[data-unit]');
  if (!b || !state) return;
  unit = b.dataset.unit;
  localStorage.setItem('unit', unit);
  renderUnits();
  renderOverview();
  // Keep opened syncs open while their prices change.
  const open = [...$('historyList').querySelectorAll('details')].map((d) => d.open);
  renderHistory();
  $('historyList').querySelectorAll('details').forEach((d, i) => { d.open = open[i]; });
  if ($('tab-pins').classList.contains('active')) searchItems();
  renderWealth();
});

$('btnSync').addEventListener('click', (e) => busy(e.target, async () => {
  lastReport = await invoke('sync_now', { dryRun: false });
  notify(`Synced ${lastReport.league}: ${lastReport.summary.headline}.`);
  await load();
}).catch(() => load()));

$('btnPreview').addEventListener('click', (e) => busy(e.target, async () => {
  e.target.textContent = 'Fetching prices…';
  lastReport = await invoke('sync_now', { dryRun: true });
  document.querySelector('#tabs button[data-tab="overview"]').click();
  renderOverview();
}).catch(() => {}));

$('btnRollback').addEventListener('click', (e) => busy(e.target, async () => {
  if (!confirm('Restore the filter files from before the last sync?')) return;
  const files = await invoke('rollback', { n: 1 });
  notify(`Restored ${files.length} files.`);
}).catch(() => {}));

$('ovPaused').addEventListener('change', async () => {
  const c = structuredClone(state.config);
  c.paused = $('ovPaused').checked;
  await invoke('save_config', { config: c });
  await load();
});

$('btnSsfCustom').addEventListener('click', () => invoke('open_path', { which: 'ssf_custom' }).catch((e) => notify(String(e))));
$('btnCustom').addEventListener('click', () => invoke('open_path', { which: 'custom' }).catch((e) => notify(String(e))));
$('btnFolder').addEventListener('click', () => invoke('open_path', { which: 'filters' }).catch((e) => notify(String(e))));
$('btnData').addEventListener('click', () => invoke('open_path', { which: 'data' }).catch((e) => notify(String(e))));
$('btnChangelog').addEventListener('click', () => invoke('open_path', { which: 'changelog' }).catch((e) => notify(String(e))));

T.event.listen('status', (ev) => {
  if (!state) return;
  state.status = ev.payload;
  renderStatus(ev.payload, null);
  invoke('get_state').then((s) => { takeState(s); $('statusLine').textContent = s.status_line; renderUnits(); renderOverview(); renderHistory(); });
});

setInterval(() => state && renderStatus(state.status, state.status_line), 30000);
load().catch((e) => notify(String(e), 8000));
