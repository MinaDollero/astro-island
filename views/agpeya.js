// Agpeya tab: the seven hours of the Coptic book of hours at their fixed clock times
// (Prime 6:00, Terce 9:00, Sext 12:00, None 15:00, Vespers 18:00, Compline 21:00,
// Midnight 00:00), the next hour with a live countdown, and the idle/vertical pill slides.
// The schedule comes from the app (nova-prayer HOURS, the "prayer" channel — the name
// stays); the same fixed times are the fallback if no snapshot has arrived. No alerts:
// the Bible verse at each hour is views/verse.js. (Element ids keep their pr- prefix.)
(() => {
  const ORDER = ['prime', 'terce', 'sext', 'none', 'vespers', 'compline', 'midnight'];
  const NAMES = { prime: 'باكر', terce: 'الثالثة', sext: 'السادسة', none: 'التاسعة', vespers: 'الغروب', compline: 'النوم', midnight: 'نصف الليل' };
  const TRANS = { prime: 'Prime', terce: 'Terce', sext: 'Sext', none: 'None', vespers: 'Vespers', compline: 'Compline', midnight: 'Midnight' };
  const FIXED = { prime: '06:00', terce: '09:00', sext: '12:00', none: '15:00', vespers: '18:00', compline: '21:00', midnight: '00:00' };

  const view = $('#v-prayer');
  const listEl = $('#pr-list');

  let data = null;

  const pad = (n) => String(n).padStart(2, '0');
  const ymd = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  // "HH:MM" on `date` (local clock; Midnight 00:00 closes the day, so it lands on the next)
  function at(date, hhmm) {
    const [y, mo, d] = date.split('-').map(Number);
    const [h, mi] = hhmm.split(':').map(Number);
    return new Date(y, mo - 1, d + (h === 0 && mi === 0 ? 1 : 0), h, mi);
  }
  const clock = (d) => d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  const left = (ms) => {
    const s = Math.max(0, Math.floor(ms / 1000));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return h ? `${h}:${pad(m)}:${pad(s % 60)}` : `${m}:${pad(s % 60)}`;
  };
  const shortLeft = (ms) => {
    const m = Math.max(0, Math.ceil(ms / 60000));
    return m >= 60 ? `${Math.floor(m / 60)}:${pad(m % 60)}` : `${m}m`;
  };

  // Today's and tomorrow's hours: the app's snapshot when it is today's, the fixed times
  // otherwise (they are the same times; the snapshot is the one source the widgets share).
  function days() {
    const now = new Date();
    const today = ymd(now);
    const tomorrow = ymd(new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1));
    if (data?.today?.date === today && data.today.times?.prime) return { today: data.today, tomorrow: data.tomorrow };
    if (data?.tomorrow?.date === today && data.tomorrow.times?.prime) return { today: data.tomorrow, tomorrow: { date: tomorrow, times: FIXED } };
    return { today: { date: today, times: FIXED }, tomorrow: { date: tomorrow, times: FIXED } };
  }

  function nextHour(d, now) {
    for (const k of ORDER) {
      const t = at(d.today.date, d.today.times[k]);
      if (t > now) return { key: k, time: t };
    }
    // past Midnight: tomorrow's Prime
    return { key: 'prime', time: at(d.tomorrow.date, d.tomorrow.times.prime) };
  }

  function renderList(d, next, now) {
    listEl.innerHTML = '';
    for (const k of ORDER) {
      const t = at(d.today.date, d.today.times[k]);
      const row = document.createElement('div');
      row.className = 'pr-row';
      if (next && next.key === k && next.time.getTime() === t.getTime()) row.classList.add('next');
      else if (t <= now) row.classList.add('past');
      row.innerHTML = `<b>${NAMES[k]} <small class="pr-trans" dir="ltr">${TRANS[k]}</small></b><span dir="ltr">${clock(t)}</span>`;
      listEl.append(row);
    }
  }

  let lastListKey = '';
  function tick() {
    const d = days();
    view.classList.remove('loading');
    $('.pr-slide').hidden = false;
    $('#v-pr-item').hidden = false;

    const now = new Date();
    const next = nextHour(d, now);
    const ms = next.time - now;
    $('#pr-next-name').textContent = NAMES[next.key];
    $('#pr-count').textContent = left(ms);
    $('#pr-next-time').textContent = `${next.time.toDateString() === now.toDateString() ? 'اليوم' : 'غدًا'} ${clock(next.time)} · ${TRANS[next.key]}`;
    $('#i-pr-name').textContent = NAMES[next.key];
    $('#i-pr-time').textContent = clock(next.time);
    $('#i-pr-left').textContent = left(ms);
    $('#v-pr-name').textContent = NAMES[next.key];
    $('#v-pr-left').textContent = shortLeft(ms);

    // the list only changes when an hour passes
    const key = `${d.today.date}-${next.key}`;
    if (key !== lastListKey) {
      lastListKey = key;
      renderList(d, next, now);
    }
  }

  // for the morning card: the next hour as text
  window.nextHourText = () => {
    const now = new Date();
    const n = nextHour(days(), now);
    return `${NAMES[n.key]} ${clock(n.time)}`;
  };

  bridge.onPrayer((p) => {
    data = p;
    lastListKey = '';
    tick();
  });
  bridge.prayerSnapshot().then((p) => {
    if (p && !data) {
      data = p;
      tick();
    }
  });
  setInterval(tick, 1000);
  tick();
})();
