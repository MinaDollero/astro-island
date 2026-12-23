// Synced lyrics for the playing track (nova-services lyrics.rs behind bridge.lyrics), shown
// two ways from one shared state: a compact three-line strip inside the media view, under the
// transport controls, which follows the playing track whenever the media tab is expanded, and
// the fuller الكلمات overlay panel over the view (button in .m-head) for a larger read. Both
// show the same fixed three-line window - the line before, the current line emphasised in the
// centre, the line after, outer two dimmed. It is a layout, not a scroll position: three
// slots, the middle one is always the current line, and the window moves as the track plays
// (browser sessions too, via renderer.js mediaPos, the same interpolated position as the seek
// bar). Arabic/English switch (one in the strip, one in the overlay, kept in sync): the
// song's own language by default; LRCLIB (the only source) has no translation variant, so
// the other side always says لا توجد ترجمة متاحة plainly - never a machine translation. Attribution lives in the
// overlay only, so the strip stays clean. The strip's height is reserved in every state
// (loading / not-found / instrumental / no-track are one compact line in the same box), so
// nothing in the media view jumps as lyrics arrive. Clicking a timed slot seeks there.
//
// Fetching follows the track whether or not the overlay is open - the strip is always on show
// in the expanded media tab, so the lyrics are fetched on load and on every track change
// (never with no track; the backend caches 50 tracks on disk for a week, so a repeat track is
// instant). The backend asks LRCLIB alone (exact get, artist+title search, title-only
// search inside one deadline) and answers within ~14 s worst case, usually under a
// second; the watchdog below only fires if that contract breaks.
// One fetch per track:
// a sequence guard drops stale answers, and a fetch that did not know the duration is retried
// once when it becomes known. The language switch is instant from memory when the variant
// is already fetched; clicked while a fetch is in flight it is remembered (pendingLang) and
// applied the moment the answer lands, with a جارٍ التحميل indicator meanwhile - it used to
// be silently dropped (result was null during the fetch, and the duration retry discarded
// the shown lyrics back to "loading"), which read as a hang: click, nothing, then the
// default language appeared seconds later. A refetch now keeps the current language on
// show until the new answer arrives. A single 250 ms timer runs always: follow() is a key compare
// and tick() a scan of the line times, and slots are only re-rendered when the current line
// changes, so the idle cost is negligible next to the island's own frame loop.

// Pure window logic, kept separate so it can be unit-tested under node.
const LyricsWindow = (() => {
  // Index of the current line at `pos`: the last line whose time has come,
  // -1 before the first line. Lines without a time never become current
  // by position alone (they keep the previous index).
  function currentAt(lines, pos) {
    let i = -1;
    for (let j = 0; j < lines.length; j++) {
      const t = lines[j]?.t;
      if (typeof t === 'number' && Number.isFinite(t) && t <= pos) i = j;
    }
    return i;
  }
  // The three slots for current index i: [prev, current, next] indices,
  // -1 for an empty slot (before the first line current is empty and the
  // first line sits in next; after the last, next is empty).
  function slots(i, n) {
    if (n <= 0) return [-1, -1, -1];
    if (i < 0) return [-1, -1, 0];
    return [i - 1 >= 0 ? i - 1 : -1, i, i + 1 < n ? i + 1 : -1];
  }
  // Bidi segments: Latin/digit runs inside an Arabic line are isolated
  // LTR islands (rendered as <bdi class=ly-ltr>), Arabic runs stay RTL;
  // neutrals (spaces/punctuation) attach to the run before them, so
  // "أنا بحبك يا Baby، دايمًا!" keeps Baby in place with its comma after
  // it in reading order and nothing reorders when the highlight moves.
  function segments(text) {
    const out = [];
    const re = /[A-Za-z0-9]+(?:[ .,'&+-][A-Za-z0-9]+)*/g;
    let last = 0, m;
    while ((m = re.exec(text || ''))) {
      if (m.index > last) out.push({ text: text.slice(last, m.index), dir: 'rtl' });
      out.push({ text: m[0], dir: 'ltr' });
      last = m.index + m[0].length;
    }
    if (last < (text || '').length) out.push({ text: text.slice(last), dir: 'rtl' });
    return out.length ? out : [{ text: text || '', dir: 'rtl' }];
  }
  return { currentAt, slots, segments };
})();
if (typeof module !== 'undefined' && module.exports) module.exports = LyricsWindow;

(() => {
  if (typeof document === 'undefined') return; // node unit tests load only the pure part
  const view = $('#v-media');
  const head = view?.querySelector('.m-head');
  const body = view?.querySelector('.m-body');
  if (!view || !head || !body || !bridge.lyrics) return;

  const MSG = {
    loading: 'جارٍ البحث عن الكلمات…',
    'not-found': 'لم يتم العثور على كلمات لهذا المقطع.',
    instrumental: 'مقطع موسيقي بدون كلمات.',
    'no-track': 'لا يوجد مقطع يعمل الآن.',
    'no-translation': 'لا توجد ترجمة متاحة لهذا المقطع.',
  };
  const arabic = (s) => /[\u0600-\u06FF\u0750-\u077F\uFB50-\uFDFF\uFE70-\uFEFF]/.test(s || '');
  const langSwitch = `
      <span class="ly-lang" role="group" aria-label="Lyrics language">
        <button type="button" data-lang="ar">عربي</button><button type="button" data-lang="en">EN</button>
      </span>`;
  const windowHtml = `
    <div class="ly-window">
      <div class="ly-slot ly-prev"></div>
      <div class="ly-slot ly-cur"></div>
      <div class="ly-slot ly-next"></div>
    </div>
    <div class="ly-msg" dir="rtl" lang="ar" hidden></div>`;

  const btn = document.createElement('button');
  btn.id = 'lyrics-btn';
  btn.className = 'pill small lyrics-btn';
  btn.type = 'button';
  btn.title = 'كلمات الأغنية';
  btn.setAttribute('aria-label', 'Song lyrics');
  btn.textContent = 'الكلمات';
  head.append(btn);

  // The strip: last child of .m-body, under .controls. With no track the media row is hidden
  // (#v-media.none .media) and the empty state shows instead, so follow() moves the strip to
  // be a direct child of the view then - same reserved height, under the empty state, still
  // showing its one-line message rather than vanishing and leaving a gap.
  const strip = document.createElement('div');
  strip.id = 'lyrics-strip';
  strip.className = 'ly-strip';
  strip.innerHTML = `
    <div class="ly-strip-head">
      <span class="ly-strip-label" lang="ar">الكلمات</span>
      <span class="ly-loading" dir="rtl" lang="ar" hidden>جارٍ التحميل…</span>${langSwitch}
    </div>${windowHtml}`;
  body.append(strip);

  const panel = document.createElement('div');
  panel.id = 'lyrics-panel';
  panel.hidden = true;
  panel.innerHTML = `
    <div class="ly-head">
      <span class="ly-title" dir="auto"></span>
      <span class="ly-loading" dir="rtl" lang="ar" hidden>جارٍ التحميل…</span>${langSwitch}
      <button class="mini-btn ly-close" type="button" aria-label="Close lyrics">${ICON_X}</button>
    </div>${windowHtml}
    <div class="ly-tools">
      <span class="ly-off" dir="rtl" lang="ar">التوقيت</span>
      <button type="button" class="mini-btn" data-off="-0.5" title="Earlier">−0.5</button>
      <span class="ly-off-val">0.0s</span>
      <button type="button" class="mini-btn" data-off="0.5" title="Later">+0.5</button>
      <button type="button" class="mini-btn ly-off-reset" dir="rtl" lang="ar">تصفير</button>
      <button type="button" class="mini-btn ly-fix" dir="rtl" lang="ar">تصحيح السطر</button>
    </div>
    <div class="ly-editor" hidden>
      <input class="ly-editor-input" type="text" dir="auto" maxlength="500">
      <button type="button" class="mini-btn ly-editor-save" dir="rtl" lang="ar">حفظ</button>
      <button type="button" class="mini-btn ly-editor-cancel" dir="rtl" lang="ar">إلغاء</button>
    </div>
    <a class="ly-src" href="#" dir="auto" hidden></a>`;
  view.append(panel);

  // The two renderers over the shared state below; every state change paints both.
  const surfaces = [strip, panel].map((root) => ({
    root,
    windowEl: root.querySelector('.ly-window'),
    slotEls: [...root.querySelectorAll('.ly-slot')],
    msgEl: root.querySelector('.ly-msg'),
  }));
  const srcEl = panel.querySelector('.ly-src');
  const loadingEls = [...view.querySelectorAll('.ly-loading')];
  const titleEl = panel.querySelector('.ly-title');
  const langBtns = [...view.querySelectorAll('.ly-lang button')]; // strip + overlay switches

  let open = false; // overlay only; the strip and the fetching do not depend on it
  let seq = 0; // fetch sequence: only the latest answer is shown
  let key = null; // title|artist held (or being fetched)
  let keyDur = 0; // duration that fetch knew (0 = unknown: retry once it is known)
  let retried = false;
  let status = 'no-track'; // last message kind, or 'ok' while lines are on show
  let result = null; // last ok payload (original only; translation is always null)
  let viewLang = 'ar'; // language on show; default is the song's own
  let lines = []; // active variant lines [{t, text}]
  let current = -2; // current index in `lines` (-1 = before the first)
  let pendingLang = null; // language clicked while a fetch was in flight
  let fetching = false;
  let offset = 0; // user timing nudge, seconds (+ = lyrics later), per track
  let corrections = {}; // {lineIndex: text}, saved locally via the backend
  const offValEl = panel.querySelector('.ly-off-val');
  const editorEl = panel.querySelector('.ly-editor');
  const editorInput = panel.querySelector('.ly-editor-input');
  let editingIdx = -1;

  const track = () => {
    const m = state.media || {};
    return m.has && m.title ? { title: m.title, artist: m.artist || '', dur: m.dur || 0 } : null;
  };

  // The variant for a language: the original when it is the song's language,
  // else null - LRCLIB has no translation variant to show.
  function variantFor(lang) {
    if (!result) return null;
    if (lang === result.lang) {
      return { lines: result.lines, attribution: result.attribution, url: result.url, kind: 'original' };
    }
    const t = result.translation;
    if (t && t.lang === lang) return t;
    return null;
  }

  // Both switches always agree: same selected side, same dimming of a side with nothing
  // behind it. The dimmed side stays selectable so "no translation" is said plainly in the
  // view, not hidden behind a dead button.
  function syncLangBtns() {
    const wanted = pendingLang || viewLang;
    langBtns.forEach((b) => {
      b.classList.toggle('on', b.dataset.lang === wanted);
      b.classList.toggle('none', !fetching && !variantFor(b.dataset.lang));
    });
    loadingEls.forEach((el) => { el.hidden = !fetching; });
  }

  function showMsg(kind) {
    status = MSG[kind] ? kind : 'not-found';
    lines = [];
    current = -2;
    for (const s of surfaces) {
      s.windowEl.hidden = true;
      s.msgEl.textContent = MSG[status];
      s.msgEl.hidden = false;
    }
    srcEl.hidden = true;
    syncLangBtns();
  }

  function setLang(lang) {
    viewLang = lang;
    const v = variantFor(lang);
    if (!v || !Array.isArray(v.lines) || !v.lines.length) {
      showMsg('no-translation');
      // Attribution states the position honestly even with nothing to show (overlay only).
      srcEl.textContent = 'لا توجد ترجمة منشورة متاحة — الكلمات الأصلية فقط';
      srcEl.dataset.url = '';
      srcEl.hidden = false;
      return;
    }
    status = 'ok';
    for (const s of surfaces) {
      s.msgEl.hidden = true;
      s.windowEl.hidden = false;
    }
    lines = v.lines.map((l, i) => ({
      t: typeof l.t === 'number' ? l.t : null,
      text: corrections[i] || l.text || '',
    }));
    const kindLabel = 'الكلمات الأصلية';
    srcEl.textContent = v.attribution ? `${v.attribution} • ${kindLabel}` : kindLabel;
    srcEl.dataset.url = v.url || '';
    srcEl.hidden = false;
    syncLangBtns();
    current = -2;
    tick(true);
  }

  function showResult(r) {
    fetching = false;
    if (!r || r.status !== 'ok' || !Array.isArray(r.lines) || !r.lines.length) {
      result = null;
      pendingLang = null;
      showMsg(r?.status);
      return;
    }
    result = r;
    offset = typeof r.user?.offset === 'number' ? r.user.offset : 0;
    corrections = (r.user && r.user.corrections) || {};
    syncOffset();
    // A language clicked during the fetch wins; otherwise the automatic
    // choice is the default: the song's own language.
    const want = pendingLang;
    pendingLang = null;
    setLang(want || (r.lang === 'en' ? 'en' : 'ar'));
  }

  function fetchLyrics(tr) {
    const mine = ++seq;
    key = `${tr.title}|${tr.artist}`;
    keyDur = tr.dur;
    titleEl.textContent = tr.artist ? `${tr.title} · ${tr.artist}` : tr.title;
    fetching = true;
    // Keep whatever is on show (the duration retry refetches the same track;
    // blanking it to "loading" and dropping switch clicks was the hang).
    // Only a first fetch with nothing held shows the loading message.
    if (!result) showMsg('loading'); else syncLangBtns();
    // Watchdog: backend deadline is ~14 s; never sit on "loading" past 16 s.
    const watchdog = setTimeout(() => {
      if (mine === seq) { fetching = false; pendingLang = null; if (!result) showMsg('not-found'); else syncLangBtns(); }
    }, 16000);
    bridge.lyrics({ title: tr.title, artist: tr.artist, dur: tr.dur })
      .then((r) => { clearTimeout(watchdog); if (mine === seq) showResult(r); })
      .catch(() => {
        clearTimeout(watchdog);
        if (mine === seq) { fetching = false; pendingLang = null; if (!result) showMsg('not-found'); else syncLangBtns(); }
      });
  }

  function placeStrip(hasTrack) {
    const parent = hasTrack ? body : view;
    if (strip.parentElement !== parent) parent.append(strip);
  }

  // Follow the track always (the strip is on show in the expanded media tab): fetch on a
  // title/artist change, retry once when a duration that was unknown becomes known (it picks
  // the right version of the song), and say so plainly when nothing is playing.
  function follow() {
    const tr = track();
    placeStrip(!!tr);
    if (!tr) {
      if (key !== null || status !== 'no-track') {
        seq++; // an answer landing after the track ended is dropped
        key = null;
        result = null;
        fetching = false;
        pendingLang = null;
        titleEl.textContent = '';
        function syncOffset() {
    offValEl.textContent = `${offset > 0 ? '+' : ''}${offset.toFixed(1)}s`;
  }
  function saveUser() {
    const tr = track();
    if (!tr || !bridge.lyricsUserSave) return;
    bridge.lyricsUserSave({ title: tr.title, artist: tr.artist, dur: keyDur || tr.dur, offset, corrections })
      .catch(() => {});
  }
  panel.querySelectorAll('[data-off]').forEach((b) => b.addEventListener('click', () => {
    offset = Math.max(-30, Math.min(30, offset + parseFloat(b.dataset.off)));
    syncOffset(); saveUser(); tick(true);
  }));
  panel.querySelector('.ly-off-reset').addEventListener('click', () => {
    offset = 0; syncOffset(); saveUser(); tick(true);
  });
  panel.querySelector('.ly-fix').addEventListener('click', () => {
    if (current < 0 || !lines[current]) return;
    editingIdx = current;
    editorInput.value = lines[current].text;
    editorEl.hidden = false;
    editorInput.focus();
  });
  panel.querySelector('.ly-editor-cancel').addEventListener('click', () => { editorEl.hidden = true; });
  panel.querySelector('.ly-editor-save').addEventListener('click', () => {
    if (editingIdx < 0) return;
    const text = editorInput.value.trim();
    if (text) corrections[editingIdx] = text; else delete corrections[editingIdx];
    editorEl.hidden = true;
    saveUser();
    if (result) setLang(viewLang); // repaint with the correction in place
  });
  syncOffset();
  showMsg('no-track');
      }
      return;
    }
    const k = `${tr.title}|${tr.artist}`;
    if (k !== key) { retried = false; result = null; pendingLang = null; fetchLyrics(tr); }
    else if (!keyDur && tr.dur > 0 && !retried) { retried = true; fetchLyrics(tr); }
  }

  function renderSlot(el, idx) {
    const line = idx >= 0 ? lines[idx] : null;
    el.textContent = '';
    if (line) {
      for (const seg of LyricsWindow.segments(line.text)) {
        if (seg.dir === 'ltr' && arabic(line.text)) {
          const bdi = document.createElement('bdi');
          bdi.className = 'ly-ltr';
          bdi.dir = 'ltr';
          bdi.textContent = seg.text;
          el.append(bdi);
        } else el.append(document.createTextNode(seg.text));
      }
    }
    el.dir = line && arabic(line.text) ? 'rtl' : 'ltr';
    el.lang = line && arabic(line.text) ? 'ar' : '';
    el.classList.toggle('empty', !line);
    // Long lines shrink a step instead of pushing the window around;
    // CSS clamps overlay slots to two lines, strip slots to one.
    el.classList.toggle('long', !!line && line.text.length > 64);
    el.classList.toggle('xlong', !!line && line.text.length > 110);
    const seekable = !!line && typeof line.t === 'number';
    el.classList.toggle('seekable', seekable);
    el.title = seekable ? fmt(line.t) : '';
    el.onclick = seekable ? () => {
      bridge.mediaCmd(`seek ${(line.t + offset).toFixed(1)}`);
      state.media.pos = line.t + offset;
      state.mediaAt = performance.now();
      tick(true);
    } : null;
  }

  // Wrapped long lines grow the strip, and the island with it (inline --h,
  // capped inside the 320px window; rect reporting reads the real box, and
  // --y is clamped so the grown island stays on screen). Cleared back to
  // the stylesheet height when the lines are short again.
  function fitStrip() {
    const island = document.getElementById('island');
    if (!island) return;
    const grown = island.classList.contains('expanded') && island.classList.contains('tab-media');
    if (!grown) { view.classList.remove('ly-grown'); island.style.removeProperty('--h'); return; }
    const extra = Math.max(0, strip.scrollHeight - 88);
    view.classList.toggle('ly-grown', extra > 0);
    if (!extra) { island.style.removeProperty('--h'); return; }
    // cap from the current window height (320 CSS px at any zoom), measured
    // now rather than assumed, so a resize settles the panel immediately
    const cap = Math.max(300, window.innerHeight - 8);
    const h = Math.min(cap, 300 + extra);
    island.style.setProperty('--h', `${h}px`);
    const y = parseFloat(island.style.getPropertyValue('--y')) || 0;
    const maxY = window.innerHeight - 4;
    if (y + h > maxY) island.style.setProperty('--y', `${Math.max(0, maxY - h)}px`);
  }

  window.addEventListener('resize', () => { fitStrip(); });
  function tick(force) {
    if (!lines.length) { fitStrip(); return; }
    const i = LyricsWindow.currentAt(lines, mediaPos() - offset);
    if (i === current && !force) return;
    const moved = i !== current;
    current = i;
    const idx = LyricsWindow.slots(i, lines.length);
    for (const s of surfaces) {
      s.slotEls.forEach((el, n) => renderSlot(el, idx[n]));
      if (moved && !force) {
        // One short fade/slide as the window steps; slots are fixed-size so
        // nothing else shifts.
        s.windowEl.classList.remove('step');
        void s.windowEl.offsetWidth; // restart the animation
        s.windowEl.classList.add('step');
      }
    }
    fitStrip();
  }

  function setOpen(on) {
    open = on;
    panel.hidden = !on;
    btn.classList.toggle('on', on);
    view.classList.toggle('lyrics-open', on);
    if (on) { follow(); tick(true); } // already following; just paint the overlay now
  }

  btn.addEventListener('click', () => setOpen(!open));
  panel.querySelector('.ly-close').addEventListener('click', () => setOpen(false));
  langBtns.forEach((b) => b.addEventListener('click', () => {
    if (result && !fetching) { setLang(b.dataset.lang); return; }
    // Fetch in flight (or none held yet): remember the choice, show the
    // loading indicator, keep the current language on show. Applied in
    // showResult; bounded by the fetch watchdog, never a freeze.
    pendingLang = b.dataset.lang;
    syncLangBtns();
  }));
  srcEl.addEventListener('click', (e) => {
    e.preventDefault();
    if (srcEl.dataset.url) bridge.lyricsSource?.(srcEl.dataset.url);
  });

  showMsg('no-track');
  follow(); // fetch for whatever is already playing, overlay or not
  setInterval(() => { follow(); tick(false); }, 250);
})();
