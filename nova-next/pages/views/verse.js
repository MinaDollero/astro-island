// A random Bible verse at the times Settings › Bible lists (the verse schedule,
// verse-schedule.json via bridge.verseSchedule(); the default list is the seven Agpeya
// hours). The verse comes from psalia.com (nova-app verse.rs; st-takla.org Psalms are the
// fallback when psalia can't be fetched or parsed). One verse is kept fetched ahead, so a
// slot never waits on the network; the next is fetched as soon as this one shows. At a slot
// it waits for a calm moment (island closed, nothing else showing), retrying each minute
// for up to 30 minutes, then lets that slot go. Fail-soft throughout: no verse ready and
// the fetch fails — nothing shows, the next slot tries again. Settings › Bible › Show one
// now (bridge.onVerseNow) shows one at once, even with the switch off. The card is
// views/card.js; its reference and its اقرأ المقطع في سياقه / اقرأ الأصحاح كاملًا buttons
// open psalia.com (the app allowlists the host, router.rs verse-source). On the taskbar
// strip the card is text-only: no buttons there.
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

  function show(v) {
    const psalia = v.source !== 'st-takla';
    const ref = [v.reference || v.ref, v.translation, psalia ? 'psalia.com' : 'الأنبا تكلا هيمانوت / st-takla.org']
      .filter(Boolean).join(' · ');
    const actions = [];
    if (v.contextUrl) actions.push({ label: 'اقرأ المقطع في سياقه', url: v.contextUrl });
    if (v.chapterUrl && v.chapterUrl !== v.contextUrl) {
      actions.push({ label: 'اقرأ الأصحاح كاملًا', url: v.chapterUrl });
    }
    window.showCard?.({
      kind: 'verse',
      badge: 'آية من الكتاب المقدس',
      text: v.text,
      ref,
      refUrl: v.url || v.contextUrl || '',
      actions,
      ms: readableMs(v),
      psalm: v.psalm,
    });
    prefetch(); // the next slot's verse, fetched straight away (only while switched on)
  }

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

  // the card's reference and buttons open their page (a link can't leave the island by
  // itself); the app opens only psalia.com / st-takla.org addresses (router.rs)
  document.addEventListener('click', (e) => {
    const btn = e.target.closest?.('.rm-action');
    if (btn?.dataset.url) {
      e.preventDefault();
      e.stopPropagation();
      bridge.verseSource?.(btn.dataset.url);
      return;
    }
    const ref = e.target.closest?.('#rm-ref');
    if (!ref) return;
    if (ref.dataset.url) {
      e.preventDefault();
      e.stopPropagation();
      bridge.verseSource?.(ref.dataset.url);
      return;
    }
    const n = Number(ref.dataset.psalm); // older payloads: the psalm number alone
    if (n >= 1 && n <= 150) {
      e.preventDefault();
      e.stopPropagation();
      bridge.verseSource?.(n);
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
