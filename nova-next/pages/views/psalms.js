// The Psalms player: the 150 psalms in Arabic, played by the island itself so they keep going
// in the background. Built in and always available (no plugin). It has its own tab (title,
// play / pause, seek, next / previous, volume) and a button in the Prayer tab; the psalm is
// chosen in the Psalms window (psalms/index.html), not inside the island. The collapsed island
// stays as it is; a small book with waves sits by the prayer countdown. A psalm that ends goes
// on to the next one.
// Audio comes from st-takla.org, one request per psalm, only when it is played (no prefetch):
// https://st-takla.org/Multimedia/audio-bible/www.St-Takla.org--19_{N}.mp3, with the .ogg of
// the same name as a fallback <source>. A WebView <audio> element can't set a User-Agent, so
// the request goes out as the WebView's own.
// Beside the controls, the psalm's text (bridge.psalmsText, verse.rs behind it: the same
// st-takla.org page the attribution line opens) with the verse being recited highlighted. The
// sync is ESTIMATED, and the panel says so: the source publishes no per-verse timing, so the
// verses are spread over the audio's real duration in proportion to their length (see
// verseBoundaries). Recitation pace, pauses and any silence at the head of a recording are
// unknown here, so no fixed lead-in is invented; the −2s/+2s nudge (persisted) lets the
// listener line the highlight up by ear. Text is fetched only when a psalm is chosen/played,
// never for all 150, and a failed fetch leaves the audio untouched.
(() => {
  const LAST_KEY = 'nova.psalms.last'; // the psalm to go back to
  const VOL_KEY = 'nova.psalms.volume';
  const OFFSET_KEY = 'nova.psalms.textOffset'; // highlight nudge, seconds (see below)
  const card = $('#psalms');
  const prBtn = $('#pr-psalms');
  const audio = $('#ps-audio');
  audio.preload = 'none';

  let titles = []; // [{n, title}] from the app, 1-based through index - 1
  let n = 1; // the psalm chosen
  let loaded = 0; // the psalm the <audio> element holds, 0 for none
  let want = false; // the user wants it playing

  try {
    const last = Number(localStorage.getItem(LAST_KEY));
    if (last >= 1 && last <= 150) n = last;
  } catch {}

  const titleOf = (k) => titles[k - 1]?.title || `المزمور ${k}`;
  const status = (t) => { $('#ps-status').textContent = t; };
  const showVol = (v) => { $('#ps-vol-pct').textContent = `${Math.round(v * 100)}%`; };
  const sourceUrl = (k) => `https://st-takla.org/pub_oldtest/Arabic-Old-Testament-Books/21-Psalms/Sefr-El-Mazamir--Mazmoor-${String(k).padStart(2, '0')}.html`;
  // the attribution line covers the text now, not only the audio
  $('#ps-source').textContent = 'الصوت والنص من موقع الأنبا تكلا هيمانوت';

  // PURE-BEGIN: estimated verse timing, no DOM or audio. Kept between these markers so the
  // same code can be exercised under node outside the island.
  // A verse's share of the recording is its spoken length, approximated by its letter count:
  // spaces, tashkeel (U+064B..U+065F), the superscript alef (U+0670) and tatweel (U+0640,
  // a visual stretch, not a sound) don't count. A floor keeps a very short verse ("هللويا")
  // from being squeezed into a blink.
  const VERSE_MIN_WEIGHT = 12;
  function verseWeight(text) {
    const count = String(text || '').replace(/[\s\u0640\u064B-\u065F\u0670]/g, '').length;
    return Math.max(VERSE_MIN_WEIGHT, count);
  }
  // verses [{v, text}] spread over `duration` seconds by weight: [{v, start, end}] with
  // cumulative boundaries, the last ending exactly at duration. [] when there is nothing to
  // spread or the duration isn't known yet (metadata still loading).
  function verseBoundaries(verses, duration) {
    if (!Array.isArray(verses) || !verses.length) return [];
    if (!Number.isFinite(duration) || !(duration > 0)) return [];
    const weights = verses.map((verse) => verseWeight(verse?.text));
    const total = weights.reduce((a, b) => a + b, 0);
    let at = 0;
    return verses.map((verse, i) => {
      const start = at;
      at += (duration * weights[i]) / total;
      return { v: verse?.v, start, end: i === verses.length - 1 ? duration : at };
    });
  }
  // the verse whose estimated span contains t (clamped to the ends); -1 with no boundaries
  function verseIndexAt(bounds, t) {
    if (!bounds?.length) return -1;
    if (!(t > 0)) return 0;
    let lo = 0;
    let hi = bounds.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (bounds[mid].start <= t) lo = mid;
      else hi = mid - 1;
    }
    return lo;
  }
  // PURE-END

  // ---------- the text panel, beside the controls (styles in style-2.css) ----------
  // The expanded island is 548x232 and the view ~512x162, so the panel is a narrow column
  // next to the controls (the art shrinks to make room) and the verses scroll inside it.
  const panel = document.createElement('div');
  panel.className = 'ps-text';
  panel.dir = 'rtl';
  panel.lang = 'ar';
  panel.title = 'النص متزامن تقريبيًا مع التلاوة';
  panel.innerHTML = `
    <div class="ps-text-head">
      <span class="ps-text-note" title="النص متزامن تقريبيًا مع التلاوة">مزامنة تقريبية</span>
      <span class="ps-nudge" dir="ltr">
        <button type="button" id="ps-nudge-minus" title="تأخير النص ثانيتين" aria-label="Delay the text highlight by 2 seconds">−2s</button>
        <span id="ps-nudge-val" title="إزاحة النص" hidden></span>
        <button type="button" id="ps-nudge-plus" title="تقديم النص ثانيتين" aria-label="Advance the text highlight by 2 seconds">+2s</button>
      </span>
    </div>
    <div class="ps-verses" role="list" hidden></div>
    <div class="ps-text-msg">النص يظهر عند التشغيل</div>`;
  card.append(panel);
  const versesEl = panel.querySelector('.ps-verses');
  const textMsg = panel.querySelector('.ps-text-msg');
  const nudgeVal = panel.querySelector('#ps-nudge-val');

  let offset = 0; // seconds added to currentTime before the verse lookup (the nudge)
  try {
    const saved = Number(localStorage.getItem(OFFSET_KEY));
    if (Number.isFinite(saved)) offset = Math.max(-30, Math.min(30, saved));
  } catch {}

  let textFor = 0; // the psalm the panel shows / is loading / failed for, 0 for none
  let textState = 'idle'; // idle | loading | ready | error
  let textSeq = 0; // fetch sequence: only the latest answer is shown
  let verses = []; // [{v, text, el}] for textFor, built once per psalm
  let bounds = []; // verseBoundaries(verses, audio.duration), [] until both are known
  let currentIdx = -1;
  const textCache = new Map(); // psalm -> verses, most recent last, at most 10 (as in verse.rs)

  function showOffset() {
    nudgeVal.hidden = offset === 0;
    nudgeVal.textContent = `${offset > 0 ? '+' : '−'}${Math.abs(offset)}s`;
  }

  function textMessage(t) {
    versesEl.hidden = true;
    textMsg.textContent = t;
    textMsg.hidden = false;
  }

  // the estimated spans for the verses on show, once the audio's duration is real
  function recompute() {
    bounds = loaded === n && textFor === n ? verseBoundaries(verses, audio.duration) : [];
  }

  function centre(el, instant) {
    if (!el || !(versesEl.clientHeight > 0)) return;
    // scroll the panel only, never an ancestor (the island itself must not shift)
    const top = el.offsetTop - (versesEl.clientHeight - el.offsetHeight) / 2;
    versesEl.scrollTo({ top: Math.max(0, top), behavior: instant ? 'auto' : 'smooth' });
  }

  // highlight the verse at currentTime + offset; instant on load / seek / nudge, smooth as
  // the recitation moves on. Only the old and new verse (and their neighbours) change class,
  // so Psalm 119's 176 verses cost the same as Psalm 117's two.
  function align(instant) {
    if (!verses.length || !bounds.length || loaded !== n || textFor !== n) return;
    const idx = verseIndexAt(bounds, (audio.currentTime || 0) + offset);
    if (idx < 0) return;
    if (idx !== currentIdx) {
      const touched = new Set([currentIdx - 1, currentIdx, currentIdx + 1, idx - 1, idx, idx + 1]);
      for (const j of touched) {
        if (!verses[j]) continue;
        verses[j].el.classList.toggle('now', j === idx);
        verses[j].el.classList.toggle('near', Math.abs(j - idx) === 1);
      }
      currentIdx = idx;
      centre(verses[idx].el, instant);
    } else if (instant) {
      centre(verses[idx].el, true);
    }
  }

  // clicking a verse seeks to its estimated start (less the nudge, so the highlight lands
  // on the verse clicked)
  function seekVerse(i) {
    if (loaded !== n || !bounds[i] || !(audio.duration > 0)) return;
    audio.currentTime = Math.max(0, Math.min(audio.duration, bounds[i].start - offset));
    tick(true);
  }

  function renderVerses(k, list) {
    textFor = k;
    textState = 'ready';
    currentIdx = -1;
    const frag = document.createDocumentFragment();
    verses = list.map((verse, i) => {
      const el = document.createElement('button');
      el.type = 'button';
      el.className = 'ps-verse';
      el.setAttribute('role', 'listitem');
      const num = document.createElement('span');
      num.className = 'ps-vnum';
      num.dir = 'ltr';
      num.textContent = String(verse.v);
      const text = document.createElement('span');
      text.textContent = verse.text;
      el.append(num, text);
      el.addEventListener('click', () => seekVerse(i));
      frag.append(el);
      return { v: verse.v, text: verse.text, el };
    });
    versesEl.replaceChildren(frag);
    versesEl.scrollTop = 0;
    textMsg.hidden = true;
    versesEl.hidden = false;
    recompute();
    align(true);
  }

  function textFailed(k) {
    textFor = k;
    textState = 'error';
    verses = [];
    bounds = [];
    currentIdx = -1;
    // fail soft: the audio is unaffected, and pressing play again retries the text
    textMessage('تعذّر تحميل النص — الصوت يعمل');
  }

  // the text for a psalm being chosen/played: cache first, else one request. A newer choice
  // supersedes an answer still in flight.
  function ensureText(k) {
    if (textFor === k && textState === 'loading') return;
    if (textFor === k && textState === 'ready') { align(true); return; }
    const mine = ++textSeq;
    const cached = textCache.get(k);
    if (cached) {
      textCache.delete(k);
      textCache.set(k, cached); // most recent last
      renderVerses(k, cached);
      return;
    }
    textFor = k;
    textState = 'loading';
    verses = [];
    bounds = [];
    currentIdx = -1;
    textMessage('جارٍ تحميل النص…');
    if (!bridge.psalmsText) { textFailed(k); return; }
    bridge.psalmsText(k).then((r) => {
      if (mine !== textSeq || n !== k) return; // a newer psalm was chosen meanwhile
      const list = (Array.isArray(r?.verses) ? r.verses : [])
        .filter((verse) => Number.isFinite(verse?.v) && typeof verse?.text === 'string' && verse.text)
        .map((verse) => ({ v: verse.v, text: verse.text }));
      if (r?.n !== k || !list.length) { textFailed(k); return; }
      textCache.set(k, list);
      while (textCache.size > 10) textCache.delete(textCache.keys().next().value);
      renderVerses(k, list);
    }).catch(() => { if (mine === textSeq && n === k) textFailed(k); });
  }

  function nudge(by) {
    offset = Math.max(-30, Math.min(30, offset + by));
    try { localStorage.setItem(OFFSET_KEY, String(offset)); } catch {}
    showOffset();
    align(true);
  }
  panel.querySelector('#ps-nudge-minus').addEventListener('click', () => nudge(-2));
  panel.querySelector('#ps-nudge-plus').addEventListener('click', () => nudge(2));
  showOffset();

  // the panel was hidden (another tab, the island closed): centre the verse again on show
  let centreTimer = 0;
  const recentre = () => { clearTimeout(centreTimer); centreTimer = setTimeout(() => align(true), 60); };
  new MutationObserver(() => { if ($('#v-psalms').classList.contains('active')) recentre(); })
    .observe($('#v-psalms'), { attributes: true, attributeFilter: ['class'] });
  window.addEventListener('island:mode', (e) => {
    if (e.detail.mode === 'expanded') { clearTimeout(centreTimer); centreTimer = setTimeout(() => align(true), 560); }
  });

  function sync() {
    state.psalms = { on: want, n, name: titleOf(n) };
    card.classList.toggle('playing', want);
    $('#ps-name').textContent = titleOf(n);
    $('#ps-prev').disabled = n <= 1;
    $('#ps-next').disabled = n >= 150;
    const link = $('#ps-source');
    link.href = sourceUrl(n);
    prBtn.classList.toggle('on', want);
    island.classList.toggle('psalms-on', want);
    bridge.psalmsNow({ n, title: titleOf(n), playing: want, pos: loaded === n ? audio.currentTime || 0 : 0, dur: Number.isFinite(audio.duration) ? audio.duration : 0 });
    render();
  }

  function load(k) {
    loaded = k;
    bounds = []; // the old psalm's spans don't describe this recording
    // mp3 first, ogg as the fallback source; preload="none" keeps it to one request, on play
    audio.innerHTML = '';
    for (const [ext, type] of [['mp3', 'audio/mpeg'], ['ogg', 'audio/ogg']]) {
      const s = document.createElement('source');
      s.src = `https://st-takla.org/Multimedia/audio-bible/www.St-Takla.org--19_${k}.${ext}`;
      s.type = type;
      audio.append(s);
    }
    audio.load();
    tick(true);
  }

  function play() {
    if (loaded !== n) load(n);
    want = true;
    status('جارٍ التحميل…');
    audio.play().catch(() => {});
    ensureText(n); // text only for the psalm being played, alongside the audio
    sync();
  }

  function pause() {
    want = false;
    audio.pause();
    status('متوقف مؤقتًا');
    sync();
    // no tick: timeupdate stops, so the highlight stays where it was
  }

  // another psalm, playing at once (next / previous, the end of one, the window's choice)
  function choose(k) {
    if (!(k >= 1 && k <= 150)) return;
    n = k;
    try { localStorage.setItem(LAST_KEY, String(n)); } catch {}
    play();
  }

  function tick(instant = false) {
    const dur = Number.isFinite(audio.duration) ? audio.duration : 0;
    const pos = loaded === n ? audio.currentTime || 0 : 0;
    $('#ps-pos').textContent = fmt(pos);
    $('#ps-dur').textContent = fmt(dur);
    if (!seek.dragging) seek.set(dur > 0 ? pos / dur : 0);
    align(instant);
  }

  const seek = makeSlider($('#ps-seek'), {
    onCommit: (v) => {
      if (loaded !== n || !(audio.duration > 0)) return;
      audio.currentTime = v * audio.duration;
      tick(true); // a seek jump re-aligns at once, no smooth scroll across the psalm
    },
  });

  audio.addEventListener('playing', () => { status('يُتلى الآن'); sync(); });
  // the real duration is what the verses are spread over: (re)compute and align at once
  audio.addEventListener('loadedmetadata', () => { recompute(); tick(true); });
  audio.addEventListener('durationchange', () => { recompute(); tick(true); });
  audio.addEventListener('timeupdate', () => tick());
  audio.addEventListener('ended', () => {
    if (!want) return;
    if (n < 150) choose(n + 1);
    else { want = false; status('انتهت المزامير'); sync(); }
  });
  // both sources failed (no internet, the site is down): say so, stay on this psalm
  audio.addEventListener('error', () => {
    // an mp3 error alone is not the end: the ogg fallback may still play (networkState 3 =
    // NETWORK_NO_SOURCE, every source refused)
    if (!want || loaded !== n || audio.networkState !== 3) return;
    want = false;
    status('تعذّر التشغيل — تحقق من الاتصال');
    sync();
  }, true);

  // ---------- controls ----------
  $('#ps-play').addEventListener('click', () => (want ? pause() : play()));
  prBtn.addEventListener('click', () => (want ? pause() : play()));
  $('#ps-prev').addEventListener('click', () => choose(n - 1));
  $('#ps-next').addEventListener('click', () => choose(n + 1));
  // the list is chosen in the Psalms window
  $('#ps-pick').addEventListener('click', () => bridge.psalmsOpen());
  // the attribution line: the app opens the psalm's page (a link can't leave the island)
  $('#ps-source').addEventListener('click', (e) => { e.preventDefault(); bridge.psalmsSource(n); });

  let vol0 = 0.8;
  try {
    const v = Number(localStorage.getItem(VOL_KEY));
    if (v > 0 && v <= 1) vol0 = v;
  } catch {}
  const vol = makeSlider($('#ps-vol'), {
    onInput: (v) => { audio.volume = v; showVol(v); },
    onCommit: (v) => { try { localStorage.setItem(VOL_KEY, String(v)); } catch {} },
  });
  vol.set(vol0);
  audio.volume = vol0;
  showVol(vol0);

  // from the Psalms window: a psalm, playing at once
  bridge.onPsalmsPlay((p) => choose(Number(p?.n) || 0));

  // the lock screen / media flyout buttons (the app publishes this player as a Windows
  // media session, smtc_publish.rs): play, pause, next, previous, seek:<sec>
  bridge.onPsalmsControl?.((cmd) => {
    if (cmd === 'play') play();
    else if (cmd === 'pause') pause();
    else if (cmd === 'next') choose(n + 1);
    else if (cmd === 'prev') choose(n - 1);
    else if (typeof cmd === 'string' && cmd.startsWith('seek:') && loaded === n && audio.duration > 0) {
      audio.currentTime = Math.max(0, Math.min(audio.duration, Number(cmd.slice(5)) || 0));
      tick(true);
      sync();
    }
  });

  // keep the published session's timeline honest while playing (once a second is plenty
  // for the lock screen; sync() covers play/pause/change at once)
  let lastSentSec = -1;
  audio.addEventListener('timeupdate', () => {
    const sec = Math.floor(audio.currentTime || 0);
    if (want && sec !== lastSentSec) { lastSentSec = sec; sync(); }
  });
  bridge.psalmsList().then((list) => { titles = Array.isArray(list) ? list : []; sync(); }).catch(() => {});

  status('اضغط للتشغيل');
  sync();
  tick(true);
})();
