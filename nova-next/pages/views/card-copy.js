// The card's copy button (1.8): the Bible verse (or companion text) on the card goes to the
// clipboard as plain text: the verse, then its reference alone on the next line — no URL,
// no attribution (those stay visible on the card, they just don't go into the clipboard).
// The app writes it, quietly: it doesn't land in Nova's own clipboard history. The button
// shows a tick for a moment.
(() => {
  const btn = document.getElementById('rm-copy');
  const text = document.getElementById('rm-text');
  const ref = document.getElementById('rm-ref');
  if (!btn || !text || !bridge.copyText) return;
  const COPY = btn.innerHTML;
  const TICK = '<svg class="s" viewBox="0 0 24 24"><path d="m5 12.5 4.5 4.5L19 7"/></svg>';
  let back = null;

  btn.addEventListener('click', (e) => {
    e.stopPropagation();
    const body = (text.innerText || '').replace(/\s+/g, ' ').trim();
    if (!body) return;
    // the reference alone when the card carries one (verse cards do); otherwise the
    // ref line with any address stripped out — a link never goes into the clipboard
    const src = (ref.dataset.copyRef
      || (ref.innerText || '').replace(/https?:\/\/\S+/g, '').replace(/\S+\.(com|org|net)\b/g, ''))
      .replace(/\s+/g, ' ').trim().replace(/^[·\s]+|[·\s]+$/g, '');
    bridge.copyText(src ? `${body}\n${src}` : body);
    btn.innerHTML = TICK;
    btn.classList.add('done');
    clearTimeout(back);
    back = setTimeout(() => {
      btn.innerHTML = COPY;
      btn.classList.remove('done');
    }, 1600);
  });
})();
