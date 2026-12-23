// The big card (renamed from reminders.js when the dhikr/du'a reminders went): other views
// open it for their own messages — the Bible verse at its scheduled times (views/verse.js),
// the companion's welcome/morning/break cards, a task coming due. It sizes itself to its
// text, counts down (hovering pauses it), and closes on its × or when its time is up.
// The layer and ids keep their reminder-era names (.l-reminder, #rm-*; style.css).
(() => {
  const layer = $('.l-reminder');
  const textEl = $('#rm-text');
  const bar = $('.rm-time b');
  const WIDTH = 500;
  const V_WIDTH = 340; // docked to a side edge
  const MAX_H = 270;
  const DEFAULT_MS = 15000; // a card that brings no ms of its own

  // one inline block so the words wrap together; commas take the smaller separator style
  const body = (text) => esc(text).replace(/،/g, '<i class="sep">،</i>');
  const words = (item) => `<span>${body(item.text)}</span>`;

  // size the card to its text
  const measure = document.createElement('div');
  measure.className = 'rm-text rm-measure';
  measure.dir = 'rtl';
  document.body.append(measure);
  // companion cards bring their own (escaped) HTML and use the UI font
  const content = (item) => item.html ?? words(item);
  function fit(item) {
    if (item.html != null) {
      const w = anchor.vertical ? V_WIDTH : WIDTH;
      measure.classList.add('ui');
      measure.style.width = `${w - 44}px`;
      measure.innerHTML = item.html;
      const h = Math.min(MAX_H, Math.ceil(measure.scrollHeight) + 82 + (item.actions?.length ? 38 : 0));
      measure.classList.remove('ui');
      state.reminderSize = [w, h];
      island.style.setProperty('--rw', `${w}px`);
      island.style.setProperty('--rh', `${h}px`);
      return;
    }
    // diacritics (U+064B–065F, U+0670, U+06D6–06ED) add characters but no width
    const len = item.text.replace(/[ً-ٰٟۖ-ۭ]/g, '').length;
    let fs = len <= 40 ? 30 : len <= 80 ? 26 : 23;
    const w = anchor.vertical ? V_WIDTH : WIDTH;
    measure.style.width = `${w - 44}px`;
    measure.innerHTML = words(item);
    // long texts step the font down until they fit under MAX_H
    // padding 12 + head 24 + gaps 12 + ref 16 + bottom 16 (+38 for the verse buttons)
    const chrome = 82 + (item.actions?.length ? 38 : 0);
    for (;;) {
      measure.style.setProperty('--rm-fs', `${fs}px`);
      if (fs <= 17 || measure.scrollHeight + chrome <= MAX_H) break;
      fs -= 2;
    }
    layer.style.setProperty('--rm-fs', `${fs}px`);
    const h = Math.min(MAX_H, Math.ceil(measure.scrollHeight) + chrome);
    state.reminderSize = [w, h];
    island.style.setProperty('--rw', `${w}px`);
    island.style.setProperty('--rh', `${h}px`);
  }

  let total = 0;
  let lastTick = Date.now();

  function show(item) {
    // Gaming › Quiet play: alerts are silenced while a game is in front
    // (a verse asked for by hand still shows: it carries actions)
    if (window.__gamingQuiet && !item.actions?.length) return;
    // a new card replaces whatever was up, including the verse passage reader overlay
    const reader = document.getElementById('verse-reader');
    if (reader) reader.hidden = true;
    layer.className = `layer l-reminder ${item.kind}`;
    const english = item.html != null;
    layer.dir = measure.dir = english ? 'ltr' : 'rtl';
    layer.lang = english ? 'en' : 'ar';
    $('#rm-kind').textContent = item.badge || '';
    textEl.innerHTML = content(item);
    textEl.classList.toggle('ui', item.html != null);
    const ref = $('#rm-ref');
    ref.textContent = item.ref || '';
    // a verse card's attribution opens its source page (views/verse.js listens);
    // its buttons (read in context / whole chapter) ride in #rm-actions
    if (item.psalm) ref.dataset.psalm = item.psalm;
    else delete ref.dataset.psalm;
    if (item.refUrl) ref.dataset.url = item.refUrl;
    else delete ref.dataset.url;
    // what copy puts on the clipboard's second line: the reference alone, never the
    // attribution/link text the card shows (views/card-copy.js)
    if (item.copyRef) ref.dataset.copyRef = item.copyRef;
    else delete ref.dataset.copyRef;
    const actions = $('#rm-actions');
    actions.replaceChildren(...(item.actions || []).map((a) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'rm-action';
      b.textContent = a.label;
      if (a.url) b.dataset.url = a.url;
      if (a.act) b.dataset.act = a.act; // in-app action (verse reader), handled by its view
      return b;
    }));
    actions.hidden = !(item.actions && item.actions.length);
    fit(item);
    total = item.ms || DEFAULT_MS;
    state.reminderUntil = Date.now() + total;
    bar.style.width = '100%';
    render();
    positionIsland();
  }

  function hide() {
    state.reminderUntil = 0;
    state.hover = false; // don't spring open under the cursor when the card leaves
    render();
  }

  function tick() {
    const now = Date.now();
    const dt = now - lastTick;
    lastTick = now;
    if (!state.reminderUntil) return;
    const reading = state.hover && lastMode === 'reminder';
    layer.classList.toggle('paused', reading);
    if (reading) state.reminderUntil += dt;
    if (now >= state.reminderUntil) return hide();
    bar.style.width = `${Math.max(0, (state.reminderUntil - now) / total) * 100}%`;
  }
  setInterval(tick, 250);

  $('#rm-close').addEventListener('click', (e) => {
    e.stopPropagation();
    hide();
  });

  window.showCard = show;
  window.cardShowing = () => state.reminderUntil > Date.now();
})();
