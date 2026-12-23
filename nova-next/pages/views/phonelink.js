// Phone Link (nova-app phonelink.rs): phone notifications over the home Wi-Fi.
// The tab and view are built here; the tab only shows while the phoneLink feature
// is on (Settings › Connections), and nothing listens while it is off. Opening the
// page asks the app for a fresh four-digit pairing code, shown with this PC's LAN
// address to type on the phone. Connection state is last-seen based — there is no
// persistent connection — and labelled that way. Notifications are memory-only
// (newest first, cap 50) and also pop as an island card when they arrive.
(() => {
  const nav = $('.seg');
  const layer = $('.l-expanded');
  if (!nav || !layer || !bridge.phoneLinkGet) return;

  const tab = document.createElement('button');
  tab.className = 'tab';
  tab.dataset.tab = 'phone';
  tab.setAttribute('role', 'tab');
  tab.setAttribute('aria-label', 'Phone Link');
  tab.hidden = true;
  tab.innerHTML = '<svg class="s" viewBox="0 0 24 24"><rect x="7" y="2" width="10" height="20" rx="2.5"/><path d="M11 18.5h2"/></svg><span>Phone</span><i class="badge" id="phone-badge"></i>';
  nav.append(tab);

  const view = document.createElement('section');
  view.id = 'v-phone';
  view.className = 'view';
  view.setAttribute('role', 'tabpanel');
  view.innerHTML = `
    <div class="phone">
      <div class="phone-head">
        <b>Phone Link</b>
        <span class="phone-state" id="phone-state"></span>
        <button class="phone-btn" id="phone-clear" title="Clear the list">Clear</button>
        <button class="phone-btn" id="phone-off" title="Turn Phone Link off (closes the port)">Turn off</button>
      </div>
      <div class="phone-error" id="phone-error" hidden></div>
      <div class="phone-pair" id="phone-pair" hidden>
        <div class="phone-code" id="phone-code">····</div>
        <div class="phone-pair-txt">
          <div id="phone-addr"></div>
          <div class="sub">Type this address and code in the phone app. The code lasts 10 minutes.</div>
          <div class="sub">First time, Windows Firewall will ask — allow it, or the phone can't reach this PC.</div>
        </div>
        <button class="phone-btn" id="phone-newcode">New code</button>
      </div>
      <div class="phone-paired" id="phone-paired" hidden>
        <div id="phone-list-phones"></div>
        <button class="phone-btn" id="phone-repair">Pair another phone</button>
      </div>
      <div class="phone-list" id="phone-list"></div>
    </div>`;
  layer.append(view);

  const el = (id) => view.querySelector(`#${id}`);
  let snap = null;
  let pairing = false; // the code block is up (unpaired, or re-pairing on purpose)

  const time = (ms) => new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const dayTime = (ms) => {
    const d = new Date(ms);
    const today = new Date().toDateString() === d.toDateString();
    return today ? time(ms) : `${d.toLocaleDateString([], { month: 'short', day: 'numeric' })} ${time(ms)}`;
  };

  function stateText(s) {
    switch (s.state) {
      case 'unpaired': return 'Nothing paired yet';
      case 'never-seen': return `Paired with ${(s.phones || []).map((p) => p.name).join(', ')} — nothing received since the app started`;
      case 'connected': return `Connected — last message ${time(s.lastSeen)}`;
      case 'silent': return `Paired — silent since ${dayTime(s.lastSeen)}; the phone may be off this network`;
      default: return 'Off';
    }
  }

  function render() {
    if (!snap) return;
    el('phone-state').textContent = stateText(snap);
    const err = el('phone-error');
    err.hidden = !snap.listenError;
    err.textContent = snap.listenError
      ? `Not listening: ${snap.listenError}. Turn Phone Link off and on to retry.`
      : '';
    const showPair = pairing || !snap.paired;
    el('phone-pair').hidden = !showPair;
    el('phone-paired').hidden = showPair || !snap.paired;
    if (showPair) {
      el('phone-code').textContent = snap.pendingCode || '····';
      const addr = (snap.addresses || [])[0];
      el('phone-addr').innerHTML = addr
        ? `This PC: <b>${esc(addr)}</b> · port ${snap.port}`
        : 'No LAN address found — is this PC on Wi-Fi or Ethernet?';
    } else if (snap.paired) {
      // several phones: each named, each with its own on/off and unpair
      el('phone-list-phones').innerHTML = (snap.phones || []).map((p) => `
        <div class="phone-one">
          <span class="phone-one-name">${esc(p.name)}${p.enabled ? '' : ' (silenced)'}</span>
          <button class="phone-btn" data-phone-toggle="${esc(p.name)}" data-on="${p.enabled ? '0' : '1'}">${p.enabled ? 'Silence' : 'Unsilence'}</button>
          <button class="phone-btn" data-phone-unpair="${esc(p.name)}">Unpair</button>
        </div>`).join('');
    }
    const list = el('phone-list');
    if (!snap.notifications.length) {
      list.innerHTML = '<div class="phone-empty">No notifications yet. They appear here as the phone sends them, newest first, and are kept in memory only.</div>';
    } else {
      list.innerHTML = snap.notifications.map((n) => `
        <div class="phone-notif">
          <div class="phone-notif-head"><b>${esc(n.app || 'Phone')}</b><span>${esc(n.phone || '')} · ${dayTime(n.when || n.recv)}</span></div>
          ${n.title ? `<div class="phone-notif-title">${esc(n.title)}</div>` : ''}
          ${n.text ? `<div class="phone-notif-text">${esc(n.text)}</div>` : ''}
        </div>`).join('');
    }
    const badge = tab.querySelector('#phone-badge');
    badge.classList.toggle('on', snap.notifications.length > 0);
  }

  function apply(s) {
    if (!s) return;
    snap = s;
    if (snap.paired && pairing && snap.state === 'connected') pairing = false;
    render();
  }

  function openPage() {
    // a fresh code each time the page opens while nothing is paired
    if (!snap?.paired) {
      pairing = true;
      bridge.phoneLinkPairCode().then(apply).catch(() => {});
    } else {
      bridge.phoneLinkGet().then(apply).catch(() => {});
    }
  }

  tab.addEventListener('click', () => {
    selectTab('phone');
    openPage();
  });
  el('phone-newcode').addEventListener('click', () => {
    pairing = true;
    bridge.phoneLinkPairCode().then(apply).catch(() => {});
  });
  el('phone-repair').addEventListener('click', () => {
    pairing = true;
    bridge.phoneLinkPairCode().then(apply).catch(() => {});
  });
  el('phone-list-phones').addEventListener('click', (e) => {
    const t = e.target.closest('[data-phone-toggle]');
    const u = e.target.closest('[data-phone-unpair]');
    if (t) bridge.phoneLinkPhoneToggle?.(t.dataset.phoneToggle, t.dataset.on === '1').then(apply).catch(() => {});
    if (u) bridge.phoneLinkUnpair(u.dataset.phoneUnpair).then((s) => { apply(s); if (!s.phones?.length) openPage(); }).catch(() => {});
  });
  el('phone-clear').addEventListener('click', () => {
    bridge.phoneLinkClear().then(apply).catch(() => {});
  });
  el('phone-off').addEventListener('click', () => {
    bridge.setFeatures({ phoneLink: false });
  });

  bridge.onPhoneLink?.(apply);
  bridge.onPhoneLinkNotif?.((n) => {
    if (state.features.phoneLink !== true) return;
    window.showCard?.({
      kind: 'phone',
      badge: n.app || 'Phone',
      html: `${n.title ? `<b>${esc(n.title)}</b>` : ''}${n.text ? `<div>${esc(n.text)}</div>` : ''}`,
      ref: n.phone ? `Phone Link · ${n.phone}` : 'Phone Link',
      ms: 8000,
    });
  });

  function refreshTab() {
    const on = state.features.phoneLink === true;
    if (tab.hidden === on) {
      tab.hidden = !on;
      if (!on && state.tab === 'phone') selectTab('media');
      if (on) bridge.phoneLinkGet().then(apply).catch(() => {});
      placeSegThumb?.();
    }
  }
  window.addEventListener('island:features', refreshTab);
  refreshTab();
  // last-seen wording stays honest while the page sits open
  setInterval(() => { if (state.tab === 'phone') render(); }, 30000);
})();
