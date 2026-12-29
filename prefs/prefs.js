const $ = (s) => document.querySelector(s);
const $$ = (s) => document.querySelectorAll(s);
const api = window.prefs;

let features = {};

// ---- saved hint ----
let savedTimer = null;
function saved(text = 'Saved') {
  $('#saved').textContent = text;
  $('#saved').classList.add('on');
  clearTimeout(savedTimer);
  savedTimer = setTimeout(() => $('#saved').classList.remove('on'), 1300);
}

function nope(el) {
  el.classList.remove('nope');
  void el.offsetWidth;
  el.classList.add('nope');
}

// ---- themes: a gallery of live previews (colors from ../themes.css) ----
const THEMES = [
  ['original', 'Original Astro', 'Liquid glass'],
  ['bakka', 'Bakka', 'Deep green and gold'],
  ['outline', 'Outline', 'Glass with a clean line'],
  ['midnight', 'Midnight', 'Pure black'],
  ['forest', 'Forest', 'Pine green'],
  ['snow', 'Snow', 'Winter glass'],
  ['cat', 'Cat', 'Little ears, paws for eyes'],
  ['galaxy', 'Galaxy', 'Violet sky and stars'],
  ['aurora', 'Aurora', 'Northern lights'],
  ['ocean', 'Ocean', 'Deep blue waves'],
  ['nody', 'Nody', 'Sakura pink, flowers for eyes'],
  ['lava', 'Lava', 'Glowing embers'],
  ['retro', 'Retro', 'Pixel green'],
];
const GLASS_THEMES = ['original', 'outline', 'snow'];
$('#themes').innerHTML = THEMES.map(([id, name, desc]) => `
  <button class="th-card" role="radio" data-theme="${id}" aria-checked="false">
    <span class="th-stage">
      <span class="th-pill"><i class="th-ear l"></i><i class="th-ear r"></i><b>9:41</b><span>☀ 24°</span></span>
      <span class="th-pill wide"><i class="th-ear l"></i><i class="th-ear r"></i><i class="th-art"></i><span class="th-song">Golden Hour</span><i class="th-eq"><i></i><i></i><i></i><i></i></i></span>
      <i class="th-check" aria-hidden="true"></i>
    </span>
    <span class="th-meta"><b>${name}</b><i class="pro-badge" data-pro="themes" hidden>PRO</i><small>${desc}</small>${GLASS_THEMES.includes(id) ? '' : '<em>Lighter</em>'}</span>
  </button>`).join('');
$('#themes').addEventListener('click', (e) => {
  const card = e.target.closest('.th-card');
  if (!card || card.getAttribute('aria-checked') === 'true') return;
  $$('.th-card').forEach((c) => c.setAttribute('aria-checked', String(c === card)));
  api.setFeatures({ theme: card.dataset.theme });
  saved(`${card.querySelector('b').textContent} theme`);
});

// ---- feature switches ----
function showFeatures(f) {
  features = f;
  $$('.th-card').forEach((c) => c.setAttribute('aria-checked', String(c.dataset.theme === (f.theme || 'original'))));
  $$('[data-feature]').forEach((el) => { el.checked = !!f[el.dataset.feature]; });
  // child settings show only while every switch they depend on is on ("!key": while it is off)
  $$('[data-needs]').forEach((el) => el.classList.toggle('off', !el.dataset.needs.split(' ').every((k) => (k[0] === '!' ? !f[k.slice(1)] : f[k]))));
  // in the browser: the address bar, or stay in place with clicks passing through
  $$('[data-browser]').forEach((b) => b.setAttribute('aria-checked', String((b.dataset.browser === 'addr') === !!f.addrIsland)));
  $('#browser-hint').textContent = f.addrIsland
    ? 'Moves into the address bar, from its default place at the top'
    : 'Stays where it is; clicks go to the tabs below';
  showSteppers();
  showGaming(f);
}
$$('[data-browser]').forEach((b) => b.addEventListener('click', () => {
  api.setFeatures({ addrIsland: b.dataset.browser === 'addr' });
  saved();
}));

$$('[data-feature]').forEach((el) => el.addEventListener('change', () => {
  const key = el.dataset.feature;
  if (el.hasAttribute('data-tab') && !el.checked && ![...$$('[data-tab]')].some((t) => t.checked)) {
    el.checked = true;
    nope(el.closest('.chip'));
    $('#tabs-warn').hidden = false;
    setTimeout(() => { $('#tabs-warn').hidden = true; }, 2600);
    return;
  }
  api.setFeatures({ [key]: el.checked });
  saved();
}));

// ---- number steppers (fixed list of sensible values) ----
const stepsOf = (st) => st.dataset.steps.split(',').map(Number);
function unitText(n, unit) {
  if (unit === 'glass') return `${n} glasses`;
  if (unit === 'min') return n >= 60 && n % 60 === 0 ? `${n / 60} h` : `${n} min`;
  if (unit === '%') return `${n}%`;
  return `${n} s`;
}
function showSteppers() {
  $$('.stepper[data-num]').forEach((st) => {
    const v = features[st.dataset.num];
    st.querySelector('output').textContent = unitText(v, st.dataset.unit);
    const steps = stepsOf(st);
    st.querySelector('[data-dir="-1"]').disabled = v <= steps[0];
    st.querySelector('[data-dir="1"]').disabled = v >= steps[steps.length - 1];
  });
}
$$('.stepper[data-num]').forEach((st) => st.addEventListener('click', (e) => {
  const b = e.target.closest('button');
  if (!b) return;
  const steps = stepsOf(st);
  const v = features[st.dataset.num];
  const next = b.dataset.dir === '1' ? steps.find((s) => s > v) : [...steps].reverse().find((s) => s < v);
  if (next == null) return;
  features[st.dataset.num] = next;
  showSteppers();
  api.setFeatures({ [st.dataset.num]: next });
  saved();
}));
$('#verse-preview').addEventListener('click', () => api.previewVerse());

// ---- Bible verse times: an editable list (verse-schedule.json, router.rs) ----
// Each row is a time of day with its own switch; the island shows a verse at every
// enabled one. The default list is the seven Agpeya hours. Saved as it changes; the
// answer is the normalised list, so what is shown is what the island schedules from.
let verseTimes = [];
// every settings row has the same shape: an icon tile, title + description, then the control
const rowIcon = (paths) => `<span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24">${paths}</svg></span>`;
const ICON_CLOCK = rowIcon('<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>');
const ICON_FOLDER = rowIcon('<path d="M3 7a2 2 0 0 1 2-2h4l2 3h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/>');
const ICON_SLIDERS = rowIcon('<path d="M5 7h9M18 7h1M5 17h3M12 17h7"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>');
function showVerseTimes() {
  const box = $('#verse-times');
  box.replaceChildren(...verseTimes.map((row, i) => {
    const el = document.createElement('div');
    el.className = 'row verse-time';
    el.innerHTML = `${ICON_CLOCK}<div class="txt"><span class="row-title"><b>Verse time</b></span><small>The island shows a verse at this time</small></div>`;
    const input = document.createElement('input');
    input.type = 'time';
    input.value = row.time;
    input.setAttribute('aria-label', 'Verse time');
    input.addEventListener('change', () => {
      if (!input.value) { input.value = row.time; return; }
      verseTimes[i] = { ...row, time: input.value };
      saveVerseTimes();
    });
    const sw = document.createElement('input');
    sw.type = 'checkbox';
    sw.className = 'sw';
    sw.checked = row.enabled !== false;
    sw.setAttribute('aria-label', 'Verse at this time');
    sw.addEventListener('change', () => {
      verseTimes[i] = { ...row, enabled: sw.checked };
      saveVerseTimes();
    });
    const del = document.createElement('button');
    del.type = 'button';
    del.className = 'btn verse-time-del';
    del.textContent = 'Remove';
    del.addEventListener('click', () => {
      verseTimes.splice(i, 1);
      saveVerseTimes();
    });
    el.append(input, sw, del);
    return el;
  }));
  if (!verseTimes.length) {
    const el = document.createElement('div');
    el.className = 'row';
    el.innerHTML = `${ICON_CLOCK}<div class="txt"><small>No times — add one below</small></div>`;
    box.append(el);
  }
}
async function saveVerseTimes() {
  const savedList = await api.verseScheduleSet(verseTimes).catch(() => null);
  if (Array.isArray(savedList)) verseTimes = savedList;
  showVerseTimes();
  saved();
}
$('#verse-time-add').addEventListener('click', () => {
  verseTimes.push({ time: '07:00', enabled: true });
  saveVerseTimes();
});
api.verseSchedule?.().then((list) => {
  if (Array.isArray(list)) { verseTimes = list; showVerseTimes(); }
}).catch(() => {});

// ---- general (lives in the main process) ----
function showGeneral(g) {
  $$('[data-general]').forEach((el) => { el.checked = !!g[el.dataset.general]; });
  $$('[data-orient]').forEach((b) => b.setAttribute('aria-checked', String((b.dataset.orient === 'v') === !!g.vertical)));
  if (g.version) $('#version').textContent = `Version ${g.version}`;
  // the Store version: Windows runs the startup entry and the Store installs updates
  $('#startup-row').hidden = $('#update-row').hidden = !!g.store;
  $('#startup-store-row').hidden = !g.store;
  // battery saver: off on a PC without a battery; says when it is on right now
  const noBattery = g.battery < 0;
  $('#saver-row input').disabled = noBattery;
  $('#saver-row').classList.toggle('disabled', noBattery);
  $('#saver-note').textContent = noBattery ? 'No battery'
    : g.saver ? `On now · battery ${g.battery}%` : 'Turns all three on when the battery runs low';
}
$$('[data-support]').forEach((b) => b.addEventListener('click', () => api.openSupport(b.dataset.support)));
$$('[data-general]').forEach((el) => el.addEventListener('change', () => {
  api.setGeneral(el.dataset.general, el.checked);
  saved();
}));
$$('[data-orient]').forEach((b) => b.addEventListener('click', () => {
  api.setGeneral('vertical', b.dataset.orient === 'v');
  saved();
}));
$$('[data-general-action]').forEach((b) => b.addEventListener('click', () => {
  api.setGeneral(b.dataset.generalAction, true);
  saved('Done');
}));

// ---- location ----
function showLocation(info) {
  const manual = info?.mode === 'manual';
  $('#loc-now').textContent = manual
    ? `${info.name}${info.country ? `, ${info.country}` : ''}`
    : `Auto${info?.name ? ` · ${info.name}` : ''}`;
  $('#loc-auto').hidden = !manual;
}
async function searchCity() {
  const q = $('#loc-q').value.trim();
  const box = $('#loc-results');
  if (q.length < 2) return;
  box.hidden = false;
  box.innerHTML = '<div class="none">Searching…</div>';
  const res = await api.searchCity(q);
  if (!res) {
    box.innerHTML = '<div class="none">Search failed. Check your connection.</div>';
    return;
  }
  if (!res.length) {
    box.innerHTML = '<div class="none">No results</div>';
    return;
  }
  box.innerHTML = '';
  res.forEach((r) => {
    const b = document.createElement('button');
    b.innerHTML = '<b></b><span></span>';
    b.querySelector('b').textContent = r.name;
    b.querySelector('span').textContent = [r.admin, r.country].filter(Boolean).join(', ');
    b.addEventListener('click', () => {
      api.setLocation(r);
      box.hidden = true;
      $('#loc-q').value = '';
      saved();
    });
    box.append(b);
  });
}
$('#loc-go').addEventListener('click', searchCity);
$('#loc-q').addEventListener('keydown', (e) => { if (e.key === 'Enter') searchCity(); });
$('#loc-auto').addEventListener('click', () => {
  api.setLocation(null);
  saved();
});
api.onLocation(showLocation);
api.location().then(showLocation);

// ---- calendar ----
function showCalendar(c) {
  const el = $('#cal-status');
  if (!c?.hasUrl && !c?.updated && !c?.error) {
    el.textContent = 'Not linked';
    return;
  }
  if (c.error) {
    el.textContent = `Can't read it (${c.error})`;
    return;
  }
  const next = c.events?.find((e) => e.end > Date.now());
  el.textContent = next
    ? `Linked · next: ${next.title} ${new Date(next.start).toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' })}`
    : 'Linked · nothing in the next 24 h';
}
$('#cal-save').addEventListener('click', async () => {
  const res = await api.setCalendar($('#cal-url').value);
  if (!res?.ok) {
    $('#cal-status').textContent = 'Use an https:// or webcal:// link';
    return;
  }
  $('#cal-url').value = '';
  $('#cal-status').textContent = 'Connecting…';
  saved();
});
api.onCalendar((c) => showCalendar({ ...c, hasUrl: true }));
api.calendar().then(showCalendar);

// ---- download folders (browser downloads) ----
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
function showFolders(list) {
  $('#dl-folders').innerHTML = (list || []).map((f) => `<div class="row folder">${ICON_FOLDER}<div class="txt"><span class="row-title"><b class="path" title="${esc(f.path)}">${esc(f.path)}</b></span><small>${f.fixed ? 'Windows Downloads' : 'Watched for browser downloads'}</small></div>${f.fixed
    ? ''
    : `<button class="btn" data-folder="${esc(f.path)}" aria-label="Remove folder">✕</button>`}</div>`).join('');
}
$('#dl-folders').addEventListener('click', async (e) => {
  const b = e.target.closest('[data-folder]');
  if (!b) return;
  showFolders(await api.removeDownloadFolder(b.dataset.folder));
  saved();
});
$('#dl-folder-add').addEventListener('click', async () => {
  showFolders(await api.addDownloadFolder());
});
api.downloadFolders().then(showFolders);

// ---- media bridge health ----
async function showBridge() {
  const s = await api.bridgeStatus();
  const el = $('#bridge-state');
  el.className = `status ${s.state}`;
  el.textContent = s.state === 'ok' ? 'Running' : s.state === 'starting' ? 'Starting…' : 'Stopped';
  const detail = $('#bridge-detail');
  detail.hidden = s.state !== 'failed';
  detail.textContent = 'Allow Astro Island in your antivirus, then restart it';
}
showBridge();
setInterval(showBridge, 4000);

$('#open-log').addEventListener('click', () => api.openLog());
$('#copy-report').addEventListener('click', async () => {
  await api.copyReport();
  saved('Report copied');
});

// ---- diagnostics (EXPERIMENTAL, diagnostics.rs): pick the state, run the 30-second
// check, read or copy the report; the same report is written to a file in the data folder
let diagState = 'idle';
let diagReport = '';
$$('[data-diag-state]').forEach((b) => b.addEventListener('click', () => {
  diagState = b.dataset.diagState;
  $$('[data-diag-state]').forEach((x) => x.setAttribute('aria-checked', String(x === b)));
}));
$('#diag-run')?.addEventListener('click', async () => {
  const btn = $('#diag-run');
  btn.disabled = true;
  btn.textContent = 'Measuring…';
  const panel = $('#diag-panel');
  panel.hidden = false;
  $('#diag-note').textContent = 'Measuring for 30 seconds - leave the app in the chosen state.';
  const r = await api.diagnostics(diagState).catch(() => null);
  btn.disabled = false;
  btn.textContent = 'Run check';
  if (!r?.ok) {
    $('#diag-note').textContent = r?.error === 'already-running'
      ? 'A check is already running.'
      : 'The check could not run.';
    return;
  }
  diagReport = r.report;
  $('#diag-report').textContent = r.report;
  $('#diag-note').textContent = r.path ? `Saved to ${r.path}` : 'The report file could not be written.';
});
$('#diag-copy')?.addEventListener('click', () => {
  if (diagReport) { api.copyText(diagReport); saved('Report copied'); }
});

$('#reset-all').addEventListener('click', () => {
  api.resetFeatures();
  saved('Reset to defaults');
});

// ---- window buttons ----
$$('[data-win]').forEach((b) => b.addEventListener('click', () => api.window(b.dataset.win)));
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  if ($('#find').value) clearSearch();
  else api.window('close');
});

// ---- pages: one at a time, the last one opened is remembered ----
const PAGE_KEY = 'prefs-page';
function remembered() {
  try { return localStorage.getItem(PAGE_KEY) || 'general'; } catch { return 'general'; }
}
const links = [...$$('.side a')];
function showPage(id) {
  if (!document.getElementById(id)) id = 'general';
  $$('.page').forEach((p) => p.classList.toggle('on', p.id === id));
  links.forEach((a) => a.classList.toggle('on', a.dataset.page === id));
  $('#content').scrollTop = 0;
  try { localStorage.setItem(PAGE_KEY, id); } catch {}
}
links.forEach((a) => a.addEventListener('click', (e) => {
  e.preventDefault();
  clearSearch();
  showPage(a.dataset.page);
}));
showPage(remembered());

// ---- search: rows from every page whose title matches ----
// rows without a title (the city and calendar link fields) stay on their own page
const items = [...$$('.row, .chip, .th-card')];
const title = (el) => el.querySelector('b')?.textContent.toLowerCase() || '';
function search(q) {
  q = q.trim().toLowerCase();
  document.body.classList.toggle('searching', !!q);
  links.forEach((a) => a.classList.toggle('on', !q && a.dataset.page === remembered()));
  if (!q) {
    $$('.miss, .empty').forEach((el) => el.classList.remove('miss', 'empty'));
    $('#no-results').hidden = true;
    showPage(remembered());
    return;
  }
  for (const el of items) el.classList.toggle('miss', !title(el).includes(q));
  // a group's own heading matches too
  $$('.group').forEach((g) => {
    const head = g.querySelector('h2')?.textContent.toLowerCase().includes(q);
    if (head) g.querySelectorAll('.miss').forEach((el) => { if (title(el)) el.classList.remove('miss'); });
    g.classList.toggle('empty', !g.querySelector('.row:not(.miss):not(.off), .chip:not(.miss), .th-card:not(.miss)'));
  });
  let any = false;
  $$('.page').forEach((p) => {
    const empty = !p.querySelector('.group:not(.empty)');
    p.classList.toggle('empty', empty);
    any ||= !empty;
  });
  $('#no-results').hidden = any;
}
function clearSearch() {
  if (!$('#find').value) return;
  $('#find').value = '';
  search('');
}
$('#find').addEventListener('input', (e) => search(e.target.value));

// ---- plugins ----
let plugFilter = 'all';
let plugData = { plugins: [], error: '' };
const plugProgress = {}; // id -> 0..1 while installing
const fmtSize = (b) => (b >= 1048576 ? `${(b / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1024))} KB`);
const PLUG_ICON = '<svg viewBox="0 0 24 24"><rect x="3" y="3" width="8" height="8" rx="2"/><rect x="13" y="3" width="8" height="8" rx="2"/><rect x="3" y="13" width="8" height="8" rx="2"/><path d="M17 13v8M13 17h8"/></svg>';

function plugSettings(p) {
  return (p.settings || []).map((s) => {
    const v = p.values?.[s.key];
    if (s.type === 'bool') {
      return `<label class="row sub">${ICON_SLIDERS}<div class="txt"><span class="row-title"><b>${esc(s.label)}</b></span>${s.hint ? `<small>${esc(s.hint)}</small>` : ''}</div><input type="checkbox" class="sw" data-pset="${esc(s.key)}" ${v ? 'checked' : ''}></label>`;
    }
    return `<div class="row sub">${ICON_SLIDERS}<div class="txt"><span class="row-title"><b>${esc(s.label)}</b></span>${s.hint ? `<small>${esc(s.hint)}</small>` : ''}</div><div class="stepper" data-prange="${esc(s.key)}" data-min="${s.min}" data-max="${s.max}" data-step="${s.step}"><button data-dir="-1" aria-label="Less">−</button><output>${v}%</output><button data-dir="1" aria-label="More">+</button></div></div>`;
  }).join('');
}

function showPlugins(data = plugData) {
  plugData = data;
  const rows = data.plugins.filter((p) => plugFilter === 'all' || p.installed);
  const box = $('#plug-list');
  if (!rows.length) {
    const why = plugFilter === 'installed' ? 'No plugins installed yet'
      : data.error === 'offline' ? "Can't reach the plugin list. Check your connection." : data.error ? "Can't read the plugin list right now" : 'Loading…';
    box.innerHTML = `<div class="row"><span class="row-ico" aria-hidden="true">${PLUG_ICON}</span><div class="txt"><small>${why}</small></div></div>`;
    return;
  }
  box.innerHTML = rows.map((p) => {
    const pct = plugProgress[p.id];
    const meta = [p.installs != null ? `⬇ ${p.installs.toLocaleString('en-US')} installs` : '', `v${p.installed || p.version}`, p.size ? fmtSize(p.size) : ''].filter(Boolean).join(' · ');
    const action = pct != null || p.busy ? '<button class="btn" disabled>Installing…</button>'
      : !p.installed ? `<button class="btn accent" data-plug-install="${esc(p.id)}">Install</button>`
      : `${p.update ? `<button class="btn accent" data-plug-install="${esc(p.id)}">Update</button>` : ''}<input type="checkbox" class="sw" data-plug-enable="${esc(p.id)}" ${p.enabled ? 'checked' : ''} aria-label="On"><button class="btn danger" data-plug-remove="${esc(p.id)}">Remove</button>`;
    return `<div class="plug" data-plug="${esc(p.id)}">
      <div class="row"><span class="plug-ico">${PLUG_ICON}</span><div class="txt"><span class="row-title"><b>${esc(p.name)}</b><i class="badge free">Free</i></span><small>${esc(p.description)}</small><small class="meta">${esc(meta)}</small></div><div class="btns">${action}</div></div>
      ${pct != null ? `<div class="plug-bar-line"><b data-pct="${Math.round(pct * 100)}"></b></div>` : ''}
      ${p.installed && p.enabled ? plugSettings(p) : ''}
    </div>`;
  }).join('');
  // widths from script: the page's security policy blocks style="" in markup
  box.querySelectorAll('[data-pct]').forEach((b) => { b.style.width = `${b.dataset.pct}%`; });
}

$('#plug-list').addEventListener('click', async (e) => {
  const ins = e.target.closest('[data-plug-install]');
  const rem = e.target.closest('[data-plug-remove]');
  const step = e.target.closest('[data-prange] button');
  if (ins) {
    const id = ins.dataset.plugInstall;
    plugProgress[id] = 0;
    showPlugins();
    const ok = await api.installPlugin(id);
    if (!ok) {
      delete plugProgress[id];
      showPlugins();
      saved('Install failed');
    }
  } else if (rem) {
    api.removePlugin(rem.dataset.plugRemove);
    saved('Removed');
  } else if (step) {
    const st = step.closest('[data-prange]');
    const id = st.closest('[data-plug]').dataset.plug;
    const p = plugData.plugins.find((x) => x.id === id);
    const key = st.dataset.prange;
    const v = Math.min(Number(st.dataset.max), Math.max(Number(st.dataset.min), (p.values[key] ?? 0) + Number(step.dataset.dir) * Number(st.dataset.step)));
    p.values[key] = v;
    st.querySelector('output').textContent = `${v}%`;
    api.pluginSet(id, key, v);
    saved();
  }
});
$('#plug-list').addEventListener('change', (e) => {
  const id = e.target.closest('[data-plug]')?.dataset.plug;
  if (!id) return;
  if (e.target.dataset.plugEnable) api.enablePlugin(id, e.target.checked);
  else if (e.target.dataset.pset) api.pluginSet(id, e.target.dataset.pset, e.target.type === 'checkbox' ? e.target.checked : e.target.value);
  saved();
});
$$('[data-plug-filter]').forEach((b) => b.addEventListener('click', () => {
  plugFilter = b.dataset.plugFilter;
  $$('[data-plug-filter]').forEach((x) => x.setAttribute('aria-checked', String(x === b)));
  showPlugins();
}));
$('#plug-file').addEventListener('click', async () => {
  const r = await api.installPluginFile();
  if (!r) return;
  const note = $('#plug-note');
  note.hidden = r.ok;
  note.textContent = r.error || '';
  note.classList.toggle('warn', !r.ok);
  if (r.ok) saved('Installed');
});
api.onPluginProgress((p) => {
  if (p.done || p.error) delete plugProgress[p.id];
  else plugProgress[p.id] = p.pct;
  if (p.done) saved(`${p.name} installed`);
  showPlugins();
});
api.onPlugins(showPlugins);
api.plugins().then(showPlugins);

// a news link or the island opens a page (plugins:<id> also points at that plugin)
api.onShowPage((page) => {
  const [id, plug] = String(page).split(':');
  clearSearch();
  showPage(id);
  if (plug) setTimeout(() => document.querySelector(`[data-plug="${CSS.escape(plug)}"]`)?.scrollIntoView({ block: 'center' }), 300);
});

api.onFeatures(showFeatures);
api.onGeneral(showGeneral);
api.features().then(showFeatures);
api.general().then(showGeneral);

// ---- Gaming page ----
function showGaming(f) {
  $$('[data-gaming-size]').forEach((b) => b.setAttribute('aria-checked', String(b.dataset.gamingSize === (f.gamingStripSize || 'balanced'))));
  const oc = $('#oneclick-state');
  if (oc) oc.textContent = f.oneClick ? 'On: hover does nothing; a click opens the island' : 'Off: hovering opens the island, as today';
  const slider = $('#gaming-transparency');
  if (slider && document.activeElement !== slider) {
    slider.value = f.gamingTransparency ?? 5;
    $('#gaming-transparency-val').textContent = `${slider.value}%`;
  }
}
$$('[data-gaming-size]').forEach((b) => b.addEventListener('click', () => {
  api.setFeatures({ gamingStripSize: b.dataset.gamingSize });
  saved();
}));
$('#gaming-transparency')?.addEventListener('input', (e) => {
  $('#gaming-transparency-val').textContent = `${e.target.value}%`;
});
$('#gaming-transparency')?.addEventListener('change', (e) => {
  api.setFeatures({ gamingTransparency: Number(e.target.value) });
  saved();
});
function showGamingGames(list) {
  const games = Array.isArray(list) ? list : [];
  $('#gaming-games-title').textContent = `Additional games (${games.length})`;
  $('#gaming-games-list').textContent = games.map((g) => `${g}.exe`).join(', ');
}
$('#gaming-games-pick')?.addEventListener('click', async () => {
  const list = await api.gamingGamesPick().catch(() => null);
  if (Array.isArray(list)) { showGamingGames(list); saved(); }
});
// CPU/GPU temperature cells are injected here rather than in index.html, so the
// live strip mirrors the gaming strip (FPS, CPU%, GPU%, RAM%, latency, CPU °C,
// GPU °C) without depending on the page markup carrying them.
function ensureGamingTempCells() {
  const live = $('#gaming-live');
  if (!live) return;
  for (const [id, label] of [['gl-cpu-temp', 'CPU °C'], ['gl-gpu-temp', 'GPU °C']]) {
    if (document.getElementById(id)) continue;
    const cell = document.createElement('span');
    const small = document.createElement('small');
    small.textContent = label;
    const b = document.createElement('b');
    b.id = id;
    b.textContent = '–';
    cell.append(small, b);
    live.append(cell);
  }
}
// One probe feeds both temperatures, so the reason is shared unless exactly one
// sensor is missing: then LHM is plainly running and the missing part is named.
function gamingTempStateText(s) {
  if (!s.tempOn) return '';
  if (s.tempState === 'not-installed' || s.gpuTempState === 'not-installed') {
    return 'Libre Hardware Monitor is not installed or not running. Install it, run it, and turn on its WMI provider option.';
  }
  if (s.tempState === 'offline' && s.gpuTempState === 'ok') {
    return 'Libre Hardware Monitor reports no CPU temperature sensor.';
  }
  if (s.gpuTempState === 'offline' && s.tempState === 'ok') {
    return 'Libre Hardware Monitor reports no GPU temperature sensor.';
  }
  if (s.tempState === 'offline' || s.gpuTempState === 'offline') {
    return 'Libre Hardware Monitor is not running, or it reports no CPU or GPU temperature sensor. Run it and turn on its WMI provider option.';
  }
  return '';
}
async function pollGaming() {
  if (!$('#gaming').classList.contains('on') && !document.body.classList.contains('searching')) return;
  const s = await api.gamingStats().catch(() => null);
  if (!s) return;
  ensureGamingTempCells();
  const pct = (v) => (v == null ? '–' : `${v}%`);
  const deg = (v) => (!s.tempOn || v == null ? '–' : `${v}°`);
  $('#gl-fps').textContent = '–'; // no ETW session without administrator rights
  $('#gl-cpu').textContent = pct(s.cpu);
  $('#gl-gpu').textContent = pct(s.gpu);
  $('#gl-ram').textContent = pct(s.ram);
  $('#gl-lat').textContent = s.latency == null ? '–' : `${s.latency} ms`;
  const cpuTemp = $('#gl-cpu-temp');
  if (cpuTemp) cpuTemp.textContent = deg(s.temp);
  const gpuTemp = $('#gl-gpu-temp');
  if (gpuTemp) gpuTemp.textContent = deg(s.gpuTemp);
  $('#gaming-temp-state').textContent = gamingTempStateText(s);
  showGamingGames(s.games);
}
setInterval(pollGaming, 1000);
pollGaming();

// ---- Bluetooth (bluetooth.rs): polled only while Connections is open and the
// feature is on; battery shows only where Windows reports it.
let btBusy = false;
function btRow(d) {
  const state = d.connected ? 'Connected' : 'Paired, not connected';
  const batt = d.battery == null ? 'no battery reported by Windows' : `Battery ${d.battery}%`;
  const btn = d.canConnect
    ? `<button class="btn" data-bt="${esc(d.id)}" data-connect="${d.connected ? '0' : '1'}">${d.connected ? 'Disconnect' : 'Connect'}</button>`
    : '';
  return `<div class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="m7 7 10 10-5 5V2l5 5L7 17"/></svg></span><div class="txt"><span class="row-title"><b>${esc(d.name)}</b></span><small>${state} · ${batt}</small></div>${btn}</div>`;
}
async function pollBluetooth() {
  const list = $('#bt-list');
  if (!list || btBusy) return;
  if (!$('#connections').classList.contains('on') && !document.body.classList.contains('searching')) return;
  const on = document.querySelector('[data-feature="bluetooth"]')?.checked;
  if (!on) { list.innerHTML = ''; return; }
  btBusy = true;
  const s = await api.bluetooth().catch(() => null);
  btBusy = false;
  if (!s || s.off) { list.innerHTML = ''; return; }
  if (!s.radio) {
    list.innerHTML = '<div class="row"><div class="txt"><small>This PC has no Bluetooth radio, so there is nothing to show.</small></div></div>';
    return;
  }
  if (!s.radioOn) {
    list.innerHTML = '<div class="row"><div class="txt"><small>Bluetooth is turned off on this PC.</small></div></div>';
    return;
  }
  list.innerHTML = s.devices.length
    ? s.devices.map(btRow).join('')
    : '<div class="row"><div class="txt"><small>No paired Bluetooth devices. Pair one in Windows Settings.</small></div></div>';
  list.querySelectorAll('[data-bt]').forEach((b) => b.addEventListener('click', async () => {
    b.disabled = true;
    await api.bluetoothAction(b.dataset.bt, b.dataset.connect === '1').catch(() => null);
    setTimeout(pollBluetooth, 800);
  }));
}
setInterval(pollBluetooth, 5000);
$('#bt-settings')?.addEventListener('click', () => api.openSupport('bluetooth'));

// ---- licence (licence.rs): the features map drives the PRO badges and the gated
// switches. A switch the map closes is disabled here and stops behaving in the app,
// but its saved setting is never rewritten.
const FREE_THEMES = ['madar', 'original'];
const GATED_SWITCHES = { taskbarStrip: 'taskbar', gamingMode: 'gaming', phoneLink: 'phonelink', oneClick: 'oneclick', bluetooth: 'bluetooth' };
let licence = null;
const licDate = (ms) => new Date(ms).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' });
function licenceText(l) {
  if (!l) return 'Free - no key';
  switch (l.state) {
    case 'trial': return l.expires ? `Trial - ends ${licDate(l.expires)}` : 'Trial';
    case 'trial_over': return 'Trial ended - add a key';
    // expires 0 with an active key is a lifetime licence: no expiry, no date anywhere
    case 'pro': return l.expires ? `Pro until ${licDate(l.expires)}` : 'Pro - lifetime';
    case 'expired': return l.expires ? `Key expired on ${licDate(l.expires)}` : 'Key expired';
    case 'device_limit': return 'This key is in use on another machine';
    case 'unknown': return 'This key was not recognised';
    case 'inactive': return 'This key is not active';
    case 'bad-signature': return 'The licence reply could not be verified';
    case 'stale': return 'Could not check the licence for over a week - Pro features are off until it can';
    case 'free': return 'Free - no key';
    default: return l.unreachable ? 'Could not reach the licence server yet' : 'Checking the licence…';
  }
}
function showLicence(l) {
  if (!l) return;
  licence = l;
  const allowed = l.features || {};
  $('#licence-state').textContent = licenceText(l);
  $('#licence-remove').hidden = !l.hasKey;
  const note = $('#licence-note');
  note.textContent = l.state === 'device_limit'
    ? 'This key is already active on another machine. Free it from the panel, then activate here.'
    : l.state === 'trial' ? 'Pro features are on for the trial. Add a key to keep them.'
    : l.state === 'trial_over' ? 'The trial has ended. Type your key to turn Pro features back on.'
    : l.hasKey && l.keyHint ? `Key ${l.keyHint} on this device.` : 'Type your key to turn on Pro features on this device.';
  // badges show while the feature is gated for this user; the map decides
  $$('[data-pro]').forEach((b) => { b.hidden = !!allowed[b.dataset.pro]; });
  $$('[data-feature]').forEach((el) => {
    const gate = GATED_SWITCHES[el.dataset.feature];
    if (gate) el.disabled = !allowed[gate];
  });
  $$('.th-card').forEach((c) => { c.disabled = !allowed.themes && !FREE_THEMES.includes(c.dataset.theme); });
}
$('#licence-open')?.addEventListener('click', () => {
  const panel = $('#licence-panel');
  panel.hidden = !panel.hidden;
  if (!panel.hidden) $('#licence-key').focus();
});
$('#licence-activate')?.addEventListener('click', async () => {
  const key = $('#licence-key').value.trim();
  if (!key) { nope($('#licence-key')); return; }
  const btn = $('#licence-activate');
  btn.disabled = true;
  btn.textContent = 'Checking…';
  const l = await api.licenceActivate(key).catch(() => null);
  btn.disabled = false;
  btn.textContent = 'Activate';
  if (l?.error === 'bad-key') {
    $('#licence-note').textContent = 'That key does not look right. It should look like ASTRO-XXXX-XXXX-XXXX-XXXX.';
    nope($('#licence-key'));
    return;
  }
  if (l) { showLicence(l); saved(licenceText(l)); }
});
$('#licence-remove')?.addEventListener('click', async () => {
  const l = await api.licenceRemove().catch(() => null);
  $('#licence-key').value = '';
  if (l) { showLicence(l); saved('Licence removed from this device'); }
});
api.onLicence?.(showLicence);
api.licence?.().then(showLicence).catch(() => {});
