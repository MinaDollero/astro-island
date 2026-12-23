// A random Bible verse at the times Settings › Bible lists (the verse schedule,
// verse-schedule.json via bridge.verseSchedule(); the default list is the seven Agpeya
// hours). The verse comes from psalia.com's whole-Bible pool (nova-app verse.rs; no
// Psalms-only fallback). One verse is kept fetched ahead, so a
// slot never waits on the network; the next is fetched as soon as this one shows. At a slot
// it waits for a calm moment (island closed, nothing else showing), retrying each minute
// for up to 30 minutes, then lets that slot go. Fail-soft throughout: no verse ready and
// the fetch fails — nothing shows, the next slot tries again. Settings › Bible › Show one
// now (bridge.onVerseNow) shows one at once, even with the switch off. The card is
// views/card.js; its اقرأ المقطع في سياقه / اقرأ الأصحاح كاملًا buttons open the in-app
// passage reader below (bridge.verseChapter: psalia's per-book JSON via verse.rs, any
// book, the verse highlighted in its chapter) — the external psalia.com link is a small
// secondary action in the reader, and the reference line still opens the source. Copy
// puts the verse and its reference alone on the clipboard, no URL (views/card-copy.js).
// On the taskbar strip the card is text-only: no buttons there.
(() => {
  const DEFAULT_TIMES = ['06:00', '09:00', '12:00', '15:00', '18:00', '21:00', '00:00'];
  const WAIT_MS = 30 * 60000; // how long past a slot a verse may still wait for calm
  const enabled = () => feat('bibleVerse');
  // long enough to read the verse twice over, bounded
  const readableMs = (v) => Math.max(12000, Math.min(30000, 7000 + (v?.text?.length || 0) * 110));
  const valid = (v) => !!(v && typeof v.text === 'string' && v.text
    && typeof (v.reference || v.ref) === 'string' && (v.reference || v.ref));

  let times = DEFAULT_TIMES.map((time) => ({ time, enabled: true }));
  let ready = null; // the verse fetched ahead (verse.rs payload)
  let fetching = null; // the fetch in flight, shared by prefetch and a showing
  let timer = null; // the next slot's timer
  let generation = 0; // bumped when the switch turns off, to cancel a waiting verse

  function fetchVerse() {
    if (!bridge.verse) return Promise.resolve(null);
    fetching ??= bridge.verse()
      .then((v) => (valid(v) ? v : null))
      .catch(() => null)
      .finally(() => { fetching = null; });
    return fetching;
  }

  function prefetch() {
    if (!enabled() || ready) return;
    fetchVerse().then((v) => { if (v && enabled() && !ready) ready = v; });
  }

  let current = null; // the verse on the card, for the reader and for restoring the card

  function show(v) {
    current = v;
    closeReader();
    const ref = [v.reference || v.ref, v.translation, 'psalia.com']
      .filter(Boolean).join(' · ');
    const actions = [];
    if (verseParts(v)) {
      actions.push({ label: 'اقرأ المقطع في سياقه', act: 'context' });
      actions.push({ label: 'اقرأ الأصحاح كاملًا', act: 'chapter' });
    }
    window.showCard?.({
      kind: 'verse',
      badge: 'آية من الكتاب المقدس',
      text: v.text,
      ref,
      copyRef: v.reference || v.ref, // clipboard: verse + this alone, never the link
      refUrl: v.url || v.contextUrl || '',
      actions,
      ms: readableMs(v),
    });
    prefetch(); // the next slot's verse, fetched straight away (only while switched on)
  }

  // {code, chapter, verse} from the payload's fields or its "MAT:11:28" code
  function verseParts(v) {
    let { book: code, chapter, verse } = v || {};
    if (!code && typeof v?.code === 'string') {
      const seg = v.code.split(':');
      [code, chapter, verse] = [seg[0], Number(seg[1]), Number(seg[2])];
    }
    return /^[A-Z0-9]{2,4}$/.test(code || '') && chapter >= 1 && verse >= 1
      ? { code, chapter, verse } : null;
  }

  // ---- the passage reader: the chapter inside the app, the verse marked ----
  // An overlay on the verse card, grown to the expanded panel's 548x300 (340 wide docked
  // to a side edge; CSS px, so island zoom scales it with everything else). Context shows
  // a dozen verses either side, whole-chapter shows the chapter; both ride the one cached
  // fetch (here and in verse.rs), so switching or revisiting is instant. Fetch failure is
  // an Arabic message in the panel — never blank, never a silent trip to the browser; the
  // external link stays as a small secondary action. Esc or × returns to the verse card.
  const chapterCache = new Map(); // "MAT:11" -> payload, oldest out past 10
  let reader = null;
  let readerSeq = 0;

  function readerEl() {
    if (reader) return reader;
    reader = document.createElement('div');
    reader.id = 'verse-reader';
    reader.dir = 'rtl';
    reader.lang = 'ar';
    reader.hidden = true;
    reader.innerHTML = `
      <div class="vr-head">
        <span class="vr-title"></span>
        <button type="button" class="rm-x vr-close" aria-label="Close" title="Close">
          <svg class="s" viewBox="0 0 24 24"><path d="M18 6 6 18M6 6l12 12"/></svg>
        </button>
      </div>
      <div class="vr-body"></div>
      <div class="vr-foot">
        <span class="vr-src"></span>
        <button type="button" class="vr-ext">فتح في psalia.com</button>
      </div>`;
    document.querySelector('.l-reminder')?.append(reader);
    reader.querySelector('.vr-close').addEventListener('click', (e) => {
      e.stopPropagation();
      closeReader(true);
    });
    reader.querySelector('.vr-ext').addEventListener('click', (e) => {
      e.stopPropagation();
      const url = current?.contextUrl || current?.url;
      if (url) bridge.verseSource?.(url);
    });
    // wheel scrolls the passage, not the island behind it
    reader.querySelector('.vr-body').addEventListener('wheel', (e) => e.stopPropagation(), { passive: true });
    return reader;
  }

  function closeReader(restore) {
    if (!reader || reader.hidden) return;
    reader.hidden = true;
    readerSeq++;
    if (restore && current) show(current); // back to the verse card, fresh countdown
  }

  async function openReader(mode) {
    const parts = verseParts(current);
    if (!parts || !bridge.verseChapter) return;
    const el = readerEl();
    const seq = ++readerSeq;
    el.hidden = false;
    // grow the card to reader size and hold it open while reading (hover pause aside,
    // the countdown must not take the passage away)
    const [w, h] = anchor.vertical ? [340, 300] : [548, 300];
    state.reminderSize = [w, h];
    island.style.setProperty('--rw', `${w}px`);
    island.style.setProperty('--rh', `${h}px`);
    state.reminderUntil = Date.now() + 10 * 60000;
    positionIsland();
    render();
    const title = el.querySelector('.vr-title');
    const body = el.querySelector('.vr-body');
    const src = el.querySelector('.vr-src');
    title.textContent = current.reference || current.ref || '';
    src.textContent = [current.translation, 'psalia.com'].filter(Boolean).join(' · ');
    const key = `${parts.code}:${parts.chapter}`;
    let data = chapterCache.get(key);
    if (!data) {
      body.innerHTML = '<div class="vr-msg"><span class="vr-spin"></span>جارٍ تحميل المقطع…</div>';
      data = await bridge.verseChapter(parts).catch(() => null);
      if (seq !== readerSeq || el.hidden) return; // closed or superseded while fetching
      if (data?.verses?.length) {
        chapterCache.set(key, data);
        while (chapterCache.size > 10) chapterCache.delete(chapterCache.keys().next().value);
      }
    }
    if (!data?.verses?.length) {
      body.innerHTML = '<div class="vr-msg">تعذّر تحميل المقطع الآن. تحقّق من الاتصال وحاول مرة أخرى.</div>';
      return;
    }
    title.textContent = `${data.book} ${data.chapter}`;
    src.textContent = [data.translation, 'psalia.com'].filter(Boolean).join(' · ');
    const verses = mode === 'context'
      ? data.verses.filter((x) => Math.abs(x.n - parts.verse) <= 12)
      : data.verses;
    body.replaceChildren(...verses.map((x) => {
      const p = document.createElement('p');
      p.className = 'vr-verse' + (x.n === parts.verse ? ' vr-now' : '');
      const num = document.createElement('sup');
      num.textContent = x.n;
      p.append(num, document.createTextNode(x.t));
      return p;
    }));
    // the verse he came from, in view (context: centred; chapter: centred too, so a long
    // chapter like Psalm 119 opens at the verse, not 100 verses above it)
    requestAnimationFrame(() => {
      body.querySelector('.vr-now')?.scrollIntoView({ block: 'center' });
    });
  }

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && reader && !reader.hidden) closeReader(true);
  });

  // show one now: the ready verse, or fetch one first (twice, so a preview pressed right
  // after a failed prefetch still renders a real verse); nothing if both fetches fail
  async function showNow() {
    if (ready) {
      const v = ready;
      ready = null;
      show(v);
      return;
    }
    const v = (await fetchVerse()) || (await fetchVerse());
    if (v) show(v);
  }

  // the card's read buttons open the passage in the app; its reference line opens the
  // source page (a link can't leave the island by itself; the app opens only
  // psalia.com / st-takla.org addresses, router.rs verse-source)
  document.addEventListener('click', (e) => {
    const btn = e.target.closest?.('.rm-action');
    if (btn?.dataset.act) {
      e.preventDefault();
      e.stopPropagation();
      openReader(btn.dataset.act);
      return;
    }
    const ref = e.target.closest?.('#rm-ref');
    if (ref?.dataset.url) {
      e.preventDefault();
      e.stopPropagation();
      bridge.verseSource?.(ref.dataset.url);
    }
  });

  const busy = () => !state.visible || lastMode === 'expanded' || state.pinned || state.moving
    || focusing() || window.sceneShowing?.() || window.cardShowing?.()
    || (state.toast && Date.now() < state.toastUntil);

  // the slot has come: wait for a calm moment, a minute at a time, up to WAIT_MS past it
  function atSlot(slotAt) {
    const gen = generation;
    const attempt = () => {
      if (gen !== generation || !enabled()) return; // switched off while waiting
      if (Date.now() - slotAt > WAIT_MS) return; // too late for this slot (slept through it)
      if (busy()) {
        setTimeout(attempt, 60000);
        return;
      }
      showNow();
    };
    attempt();
  }

  // the next enabled time strictly after `from` (started mid-interval: the coming slot)
  function nextSlot(from) {
    let best = null;
    for (const addDays of [0, 1]) {
      for (const row of times) {
        if (!row.enabled) continue;
        const [h, m] = row.time.split(':').map(Number);
        const t = new Date(from.getFullYear(), from.getMonth(), from.getDate() + addDays, h, m, 0, 0);
        if (t > from && (!best || t < best)) best = t;
      }
    }
    return best;
  }

  function schedule() {
    clearTimeout(timer);
    timer = null;
    if (!enabled()) return;
    const slot = nextSlot(new Date());
    if (!slot) return; // every row off or deleted: nothing to wait for
    timer = setTimeout(() => {
      schedule(); // the following slot is set whatever this one does
      atSlot(slot.getTime());
    }, slot - Date.now());
  }

  function setTimes(list) {
    if (!Array.isArray(list)) return;
    times = list
      .filter((r) => r && /^\d{2}:\d{2}$/.test(r.time))
      .map((r) => ({ time: r.time, enabled: r.enabled !== false }));
    schedule();
  }

  // Settings › Bible › Show one now: an explicit ask, so it works with the switch off too
  bridge.onVerseNow?.(() => showNow());
  // the schedule, as saved in Settings: load it, then follow edits live
  bridge.verseSchedule?.().then(setTimes).catch(() => {});
  bridge.onVerseSchedule?.(setTimes);

  window.addEventListener('island:features', () => {
    if (enabled()) {
      prefetch();
      schedule();
    } else {
      generation++;
      ready = null;
      clearTimeout(timer);
      timer = null;
    }
  });
  schedule();
  setTimeout(prefetch, 4000);
})();
