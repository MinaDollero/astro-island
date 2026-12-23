# Astro Island changes 2026-12-23 (lyrics, Psalms, verse, Quran removal)

## Lyrics (Rust, matching the VB app)
- New `nova-next/crates/nova-services/src/lyrics.rs` (~1,300 lines, no new deps;
  `nova_core::http` on a worker thread via router `later()`).
- Order: Megalobiz synced -> SyncLRC synced -> arablyrics Arabic text -> LRCLIB ->
  Genius text-only. Arabic text paired onto foreign timing when line counts align
  (max(3,20%)), else proportional scroll. Match thresholds reject wrong songs.
  Cache cap 5, per-source throttle, 429 fixed 60s cooldown (nova_core::http exposes
  no response headers, so Retry-After cannot be read), 8s timeouts, Arabic
  attribution + source link (host allowlist in router).
- UI: `nova-next/pages/views/lyrics.js` الكلمات overlay in media view, current line
  highlighted/centred, neighbours dimmed, per-line RTL, click line to seek, Arabic
  loading/not-found/instrumental/no-track states. Channels `lyrics-get`,
  `lyrics-source` (router.rs, preload + script patches in nova-assets/build.rs,
  styles in pages/style-2.css, contract/ipc.json).

## Quran radio removed; Psalms player instead
- Deleted radio.rs, pages/radio, views/radio.js, plugins/quran-radio, tools/radio,
  router/preload/CSP/island entries, Quran verse/du'a reminder data, Quran font.
  Plugin kind "radio" refused. Grep quran|adhan|mp3quran|qurango|suwar clean.
- `nova-app/src/psalms.rs` + `pages/psalms/` window + `pages/views/psalms.js`:
  all 150, generated Arabic ordinal titles, search, favourites (psalms.json),
  play/pause/seek/prev/next in the island <audio> (same mechanism as radio),
  audio https://st-takla.org/Multimedia/audio-bible/www.St-Takla.org--19_{N}.mp3
  (+.ogg fallback), preload=none, attribution to st-takla psalm page.

## Adhan replaced with Bible verse; prayer times kept
- `nova-app/src/verse.rs` + `pages/views/verse.js`: rotating verse quoted exactly
  from st-takla.org psalm pages (windows-1256 decoded with hand-rolled table, no
  new dep), reference مزمور n : v + attribution link, 22 curated psalms, cache
  cap 10, fail-soft. Prefs toggle "Bible verse at prayer time" (verseAtPrayer).
  nova-prayer times/alerts unchanged.

## Verification / limits
- cargo check -p nova-assets passes (all build patches match once, generated
  pages correct). Lyrics unit tests (10) + verse parser/ordinal tests pass in
  standalone harnesses; parser verified on live st-takla pages.
- Full workspace cargo check stops in windows-future on Linux (pre-existing
  platform limit): nova-app/nova-services type-check and all runtime behaviour
  (WebView playback, panel layout) need the Windows/MSVC build.
- Genius lyrics path untested live (403 from build machine), graceful miss.

## Screenshot audit (Gaming/General) - not built, awaiting more screenshots
General mostly exists (language, startup, thin line; shortcut hardcoded
Ctrl+Alt+I, updates 6-hourly, taskbar strip force-disabled; colour/one-click/
saved-footer missing). Gaming essentially unbuilt (detection, strip, LHM temp,
FPS/GPU are new backend). Prefs structure differs: grouped cards, no icon
tiles/PRO badges/saved footer.

## Update 2026-12-23 #2 (Bible page, Agpeya hours, verse trigger, psalm text)
- Prayer & Dhikr settings/code removed except Bible verse; page renamed Bible
  (id="faith" kept). Keys deleted: prayerAlerts/asrHanafi/hijriAdjust/reminders/
  remindDhikr/remindDua/remindEvery/remindFor/quietHours... verseAtPrayer ->
  bibleVerse with saved-value migration. Hijri/dhikr widgets, Ramadan slide,
  island prayer alert removed. Location settings kept (weather).
- Times are now the seven Agpeya hours, fixed clock: باكر Prime 6:00, الثالثة
  Terce 9:00, السادسة Sext 12:00, التاسعة None 15:00, الغروب Vespers 18:00,
  النوم Compline 21:00, نصف الليل Midnight 00:00. nova-prayer gutted to Agpeya
  schedule + date/zone helpers; Islamic calculation/Hijri deleted.
- Verse trigger fixed (was gated on prayer alert, never showed): verse card at
  each Agpeya hour, prefetched, calm-moment retry up to 30 min, fail-soft,
  reference + st-takla link, strip when on, "Show one now" preview in prefs.
- Psalm text synced while playing (estimated, labelled مزامنة تقريبية): verses
  from st-takla via shared verse.rs parser, distributed across real duration
  weighted by letter count, highlight/scroll, seek/click re-align, -2s/+2s
  persisted nudge (no invented offset), audio-only fallback on text failure.
- site/index.html faith figure alt/copy fixed to Agpeya/Psalms.
- Verification: cargo check -p nova-assets passes; workspace stops at
  windows-future on Linux; runtime needs Windows/MSVC.

## Update 2026-12-23 #3 (psalia verse source, editable schedule, context buttons)
- Failure cause: Mina's tested build predated v6 (still showed Prayer & Dhikr
  rows v6 removed); its verse was prayer-alert-gated. v6 trigger path traced
  intact. Build v7 to test; if Prayer & Dhikr rows show, it is the old binary.
- Verse source now psalia.com: page is static (same verse per GET); rotation
  pool is /ar/data/verse-readings.json (365 readings, verified live 365/365
  parsed), fetched once per run, cached, random pick avoiding repeat. Page
  parse (data-selected-text/reference/current-verse) second fallback, st-takla
  third. Reference+translation shown, fail-soft.
- Editable verse schedule in Settings > Bible: add/remove/enable times,
  persisted verse-schedule.json, defaults seven Agpeya hours enabled.
  bibleVerse master toggle; Show one now preview fetches real verse.
- Context buttons on card: اقرأ المقطع في سياقه / اقرأ الأصحاح كاملًا from
  parsed anchor href (fallback constructed from PSA:46:10 code), host allowlist.
- Verified: verse.rs harness 6/6 tests, live psalia page+pool fixtures,
  node --check, cargo check -p nova-assets. Windows runtime still unverified.

## Update 2026-12-23 #4 (three-line lyrics, Arabic/English variants)
- Lyrics panel is a fixed three-line window (prev/current/next grid slots,
  current centre emphasised, outer dimmed), steps with interpolated position
  incl. browser sessions; no scroll list.
- عربي | EN switch defaults to song language. Translation variant only from
  explicitly-labelled published translations (Genius Translations primary;
  Megalobiz/SyncLRC/LRCLIB have no translation field, branches miss unless
  explicitly labelled upload). Transliteration rejected, no machine
  translation. None available -> لا توجد ترجمة متاحة, attribution states
  original vs published translation. Genius path untested live (403 here).

## Update 2026-12-23 #5 (panel zoom, lyrics in music panel, psalia disk cache)
- Island zoom: islandZoom feature 75-200% (Settings > Island > Size stepper,
  remembered). WebView2 ZoomFactor + window scaled by same factor, CSS
  viewport stays 640x320, everything scales proportionally, centred via
  anchor layout; rect/drag/hover/glass conversions handled. 200% needs
  >=1280 DIP-wide display for full expanded panel.
- Lyrics three-line strip inside music panel under transport (88px reserved,
  compact Arabic states, عربي|EN switch), shared fetch/state with overlay
  view, media tab expanded height 300px. Fits at 75/100/200% zoom.
- Psalia pool disk cache psalia-pool.json, 24h TTL, stale served on fetch
  failure, atomic write. No boot download when fresh.
