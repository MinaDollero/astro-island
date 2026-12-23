// The Psalms window: all 150 psalms with their Arabic titles, a search by number or title, and
// favourites. Picking one plays it on the island (the island does the playing; this window only
// chooses), and the psalm playing now is highlighted.
const $ = (s) => document.querySelector(s);
const api = window.psalms;

const GROUPS = [
  ['all', 'كل المزامير', '<path d="M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2Z"/><path d="M4 19V5M9 7h6"/>'],
  ['fav', 'المفضلة', '<path d="m12 3.5 2.6 5.3 5.9.9-4.3 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.3-4.1 5.9-.9Z"/>'],
];
const STAR = '<svg viewBox="0 0 24 24"><path d="m12 3.5 2.6 5.3 5.9.9-4.3 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.3-4.1 5.9-.9Z"/></svg>';
const EQ = '<span class="eq"><i></i><i></i><i></i></span>';

let data = { psalms: [], now: {}, favorites: [] };
let view = { group: 'all' };

// for search: no diacritics, one alef, ta marbuta and alef maqsura as their base letters,
// Arabic-Indic digits as Western ones (so ٢٣ finds 23)
const fold = (s) => String(s || '')
  .replace(/[ً-ْٰـ]/g, '')
  .replace(/[أإآ]/g, 'ا').replace(/ة/g, 'ه').replace(/ى/g, 'ي')
  .replace(/[٠-٩]/g, (d) => '٠١٢٣٤٥٦٧٨٩'.indexOf(d))
  .toLowerCase();
const el = (html) => { const t = document.createElement('template'); t.innerHTML = html.trim(); return t.content.firstElementChild; };
const isFav = (n) => data.favorites.includes(n);
const isNow = (n) => data.now.n === n;

function inGroup(g) {
  return g === 'fav' ? data.psalms.filter((p) => isFav(p.n)) : data.psalms;
}

function renderSide() {
  const box = $('#groups');
  box.innerHTML = '';
  for (const [id, name, icon] of GROUPS) {
    const a = el(`<a href="#" class="${id === 'fav' ? 'fav' : ''}"><svg viewBox="0 0 24 24">${icon}</svg><span></span><span class="n">${inGroup(id).length}</span></a>`);
    a.querySelector('span').textContent = name;
    a.classList.toggle('on', !$('#find').value.trim() && view.group === id);
    a.addEventListener('click', (e) => {
      e.preventDefault();
      $('#find').value = '';
      view = { group: id };
      render();
      $('#content').scrollTop = 0;
    });
    box.append(a);
  }
}

function starButton(n) {
  const b = el(`<button class="star${isFav(n) ? ' on' : ''}" aria-label="المفضلة">${STAR}</button>`);
  b.title = isFav(n) ? 'إزالة من المفضلة' : 'إضافة إلى المفضلة';
  b.addEventListener('click', (e) => {
    e.stopPropagation();
    api.favorite(n, !isFav(n));
  });
  return b;
}

function psalmRow(p) {
  const now = isNow(p.n);
  const row = el(`<div class="row ps${now ? ' now' : ''}${now && data.now.playing ? ' playing' : ''}"><span class="num">${p.n}</span><div class="txt"><b></b></div>${EQ}</div>`);
  row.querySelector('b').textContent = p.title;
  row.append(starButton(p.n));
  row.style.cursor = 'pointer';
  row.addEventListener('click', () => api.play(p.n));
  return row;
}

function renderList(title, list, empty) {
  const box = $('#content');
  box.append(el('<h1></h1>'));
  box.lastElementChild.textContent = title;
  if (!list.length) {
    box.append(el(`<div class="empty-note">${empty}</div>`));
    return;
  }
  const card = el('<div class="card"></div>');
  list.forEach((p) => card.append(psalmRow(p)));
  box.append(card);
}

function render() {
  renderSide();
  const box = $('#content');
  box.innerHTML = '';
  const q = fold($('#find').value.trim());
  if (q) {
    renderList('نتائج البحث', data.psalms.filter((p) => String(p.n) === q || fold(p.title).includes(q)), 'لا توجد نتائج.');
    return;
  }
  const g = GROUPS.find((x) => x[0] === view.group) || GROUPS[0];
  renderList(g[1], inGroup(g[0]), 'اضغط على ★ بجانب أي مزمور ليظهر هنا.');
}

$('#find').addEventListener('input', render);
$('#find').addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.target.value = ''; render(); } });
document.querySelectorAll('[data-win]').forEach((b) => b.addEventListener('click', () => api.window(b.dataset.win)));

api.onState((s) => {
  if (s.now) data.now = s.now;
  if (s.favorites) data.favorites = s.favorites;
  render();
});
api.data().then((d) => {
  data = { ...data, ...d };
  render();
  // open where the island is: the current psalm in view
  if (data.now.n) $('#content .row.now')?.scrollIntoView({ block: 'center' });
});
