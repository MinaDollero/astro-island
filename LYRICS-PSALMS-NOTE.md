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

## Update 2026-12-23 #6 (wheel zoom, island disappearing, lyrics speed, lock screen, Astro tab)
- Ctrl+wheel (pinch) zoom 75-200% 5%/notch, plain wheel untouched, stepper
  syncs. Edge-drag skipped (click-through window, no resize border).
- Island disappearing: cause confirmed - is_fullscreen was rect equality,
  maximized browser + auto-hide taskbar counted as fullscreen. Maximized
  windows (GetWindowPlacement/WS_MAXIMIZE) excluded; F11/game still hides
  if hideFullscreen on. Topmost re-asserted on fg change + every ~5s.
- Lyrics parallel race: timed sources concurrent, 4s timeouts, 750ms grace,
  4.5s deadline + 1.5s translation cap, worst ~6s (was ~40s+). Cache 50
  tracks disk-backed 7-day TTL. Per-source throttle locks.
- Lock screen: island can never float there (secure desktop). Psalms player
  publishes SMTC: title/artist/artwork (app icon)/transport/seek/timeline.
  Lyrics impossible there. Browser sessions not re-published (already there).
- Settings last tab renamed Astro, Coming Soon only.

## Update 2026-12-23 #7 (Arabic coverage, switch hang, ellipsis, reader, whole Bible, copy, auto-mute)
- LyricsHub adopted (synced LRC, transliterated titles only, artist agreement
  required); lyricsat rejected (misses famous songs, heavy WP pages).
- Arabic matching: full fold, transliteration similarity, suffix stripping,
  query fallbacks, artist aliases, cross-script exact-artist+duration rule.
  Coverage 10 Arabic tracks 7/10 -> 8/10 + تملي معاك plain->synced; remaining
  misses absent from all sources. Race deadline 5.5s, worst ~7s.
- Language switch hang cause: click silently dropped during fetch; now
  pendingLang + جارٍ التحميل, current language stays, instant from cache.
- Ellipsis/clamp removed; lines wrap RTL word-boundary, strip/island grow
  (cap 312px), font tiers. 120-char Arabic line: 3 lines current in strip.
- Verse reader in-app (context +-12 / whole chapter, highlighted, cached,
  external link secondary); whole-Bible verified, st-takla verse fallback
  dropped for consistency; copy = verse + reference, no URL.
- Auto-mute ads autoMuteAds default off, heuristic, per-app mute, honest
  limits (misses long ads, may mute short real clips).

## Update 2026-12-23 #8 (v12: layout settle, clipboard expand)
- Layout root cause: no WM_WINDOWPOSCHANGED handling, emit_layout dedupe,
  browser-maximize relayout gated off while island active, page resize only
  canvases. Now coalesced relayout on WINDOWPOSCHANGED/SIZE/SETTINGCHANGE/
  ACTIVATEAPP/DPI/display, browser-rect change relayouts active or not,
  renderer resize repositions, lyrics cap measured from innerHeight.
- Clipboard: click clip copies + grows island to fit full wrapped text
  (max +80px/312, scroll past), second click collapses, size restored on
  tab leave/island collapse.
- Toolchain: sandbox has no Java/Gradle/Android SDK (checked 2026-12-23).

## Update 2026-12-23 #9 (v13: lyrics LRCLIB + Genius only)
- Megalobiz/SyncLRC/arablyrics/LyricsHub deleted entirely (code, parsers,
  gates, allowlist hosts; grep clean). LRCLIB first (syncedLyrics timing),
  Genius text second, proportional labelled مزامنة تقريبية, translation
  Genius-only. Cache versioned v2 (old-source entries dropped). Worst ~7s.
- Coverage loss plainly: يا مسافر وحدك loses lyrics; تملي معاك (Arabic
  script) depends on Genius (transliterated still LRCLIB synced);
  كامل الأوصاف/قارئة الفنجان lose sync, plain proportional. Table 8/10 ->
  6-7/10. Arabic coverage thinner - cost of two-source limit.

## Update 2026-12-23 #10 (v14: experimental artwork background)
- artworkBg toggle default off (Settings > Island > Now playing,
  خلفية تجريبية من ألوان صورة الألبوم). Palette 2-3 saturated colours from
  session thumbnail (JS canvas, saturation-weighted, monochrome rejected),
  edge/corner glow, centre clear, 600ms crossfade, no-art fallback plain.
- Artwork honesty: thumbnail is real stream (not URL) for Chromium
  browsers (YouTube video thumb, YT Music album art) and Spotify desktop;
  Firefox unreliable/no session; VLC none; WMP art when tagged (untested).

## Update 2026-12-23 #11 (v15: rename to Astro Island)
- User-visible name Astro Island everywhere (window title, tray, dialogs,
  prefs i18n EN/AR Latin brand, Store DisplayName, toast, NSIS display,
  site). Kept build identity: crates, exe name, LOCALAPPDATA folder,
  updater asset pattern/FEED, window class names (another-copy detection),
  Store Identity, screenshot folder.
- NOTE: updater FEED still points at NOVA-TECH-KIT/nova-island, NOT
  MinaDollero/astro-island - decision needed to repoint.

## Update 2026-12-23 #12 (v16: updater FEED repointed)
- FEED = https://github.com/MinaDollero/astro-island/releases/latest/download/
  (old NOVA-TECH-KIT path dead; Mina changed repo copy, this tree synced).
- Rename consequence plainly: NSIS APP is build identity, so Start-menu
  shortcut and installer's own displayed name still say Nova Island.
  Changing that is a deliberate exe rename, not a string edit - not done.
- Still pointing at old org (not changed, decision needed): news.json URL
  (news.rs), plugins catalog/releases (nova-island-plugins), router
  "github" link.

## Update 2026-12-23 #13 (v17: exe rename approved)
- NSIS APP="Astro Island", APPEXE="Astro-Island.exe", File /oname, install
  folder Programs\Astro Island, shortcut Astro Island.lnk, MSIX Executable
  app\Astro-Island.exe. Cargo bin/crates/data paths/FEED/URLs unchanged.
- Final installer filename: Astro-Island-Setup-1.8.7.exe (version from
  nova-app Cargo.toml). That exact name MUST be latest.yml path and the
  release asset name or first update fails.
- New uninstall entry HKCU\...\Uninstall\Astro Island. Old entry untouched
  for manual removal: HKCU\...\Uninstall\a9c08701-fc32-5535-8c18-9dda7436a24c
  (DisplayName Nova Island, or Astro Island if v15 overwrote same key).

## Update 2026-12-23 #14 (v18: LRCLIB only)
- Genius deleted entirely (grep clean, allowlist lrclib.net only).
  Translation always none-available. Cache v3.
- Forgiving LRCLIB: cleaned query, /get -> artist+title search ->
  title-only, 14s deadline, duration <=3s, missing duration ranked not
  discarded, title sim >=0.8, artist agreement when judgeable.
- Coverage cost: تملي معاك Arabic loses Genius rescue, translations gone,
  table firm 6/10. FEED/exe rename as v17.

## Update 2026-12-23 #15 (v19: Phone Link desktop)
- TCP 47823, one JSON line in/out, pairing + notification shapes exact.
  phoneLink default off, nothing listening until on. Code shown on Phone
  tab with LAN IPv4, 10min validity, pairing remembered (salted hash),
  lockout 5 fails/5min. Notifications memory-only cap 50 newest first.
- Page: firewall-prompt line, honest states (unpaired/never-seen/
  connected/silent+last seen), bind failure shown explicitly.
- LAN plaintext by fixed format; replay possible on network.

## Update 2026-12-23 #16 (v20: settings row shape, Taskbar view, Liquid Glass)
- All 63+ settings rows one shape: icon tile, title+optional PRO badge,
  one-line description, control right; bindings preserved (157->158).
  PRO badge only Taskbar view, visual only, no licence layer.
- Taskbar view row (Island > Collapsed), exact description, default off,
  settle force-off removed; strip only while island closed/line.
- Liquid Glass + Liquid Glass Live themes (16 total). DWM acrylic rejected:
  frosts whole window rect not morphing pill, slab over maximized browser,
  no ghost/line dimming. Live uses shaped captured backdrop.

## Update 2026-12-23 #17 (v21: Gaming page)
- Rows/defaults as specified, no Makkah row, PRO visual only (Gaming mode,
  Strip size, CPU temperature). Detection: additional-games exe or true
  fullscreen non-browser; windowed unlisted not detected. Strip top-centre
  click-through, Ctrl+Alt+G hide/bring back, transparency strip bg only.
- LHM WMI temp: offline dash + plain status (not installed vs not running),
  never derived. FPS dash always (ETW needs admin, not implemented, no
  fake). GPU PDH, latency TCP connect 1.1.1.1:443 labelled.

## Update 2026-12-23 #18 (v22: licence check)
- Real endpoint, fp=sha256 MachineGuid hex, HMAC verify before trust,
  secret const next to FEED. No key = no network. Startup+6h checks,
  verified cache licence.json re-verified on load, 7-day offline grace,
  bad sig not licensed/not cached. Map-driven gating (phonelink free
  default; Madar+Original themes free, others paid; bluetooth/oneclick
  gate-ready, not built). Licence row EN/AR + Activate/Remove panel.
- Live endpoint probe NOT performed (approval timed out); first real
  activation is live proof.

## Update 2026-12-23 #19 (v23: one-click mode, Bluetooth)
- One-click Pro off default: card dismiss > media play/pause > expand;
  off = today exactly; licence map ANDs effective flag.
- Bluetooth Pro off default: WinRT paired classic+BLE, battery only via
  GATT 0x180F on connected BLE else "no battery reported by Windows";
  connect/disconnect BLE only (classic no API, no dead button); no radio
  plain state; pairing via ms-settings:bluetooth.

## Update 2026-12-23 #20 (v24: one-click corrected, notifications, media picker, GPU temp, clipboard, Arabic lyrics, diagnostics, trial)
- One-click = opens on click not hover; single hover path gated, click untouched.
- Notifications one gate: dedupe 10s, DND drops local+phone, multi-phone
  per-phone silence, gaming silences all + restores prior state exactly.
- Media session picker with quiet fallback note; artwork/lyrics follow pick.
- Gaming GPU temp LHM honest dash; balanced/wide show five stats + FPS/Ping.
- Clipboard persists clips-history.json local, cap 50 unpinned/10 pins,
  search, paste plain, clear keeps pins.
- Arabic LRCLIB matching (aliases both scripts, q search, closest duration),
  coverage 5/7->7/7 tested, RTL bdi, offset nudge + corrections local.
- Diagnostics EXPERIMENTAL 30s window sampler-subtracted; trial server-led
  row states, no local clock.
