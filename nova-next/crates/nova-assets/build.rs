// Embeds the app's page files from the repo root, exactly as they are, and writes a SHA-256 manifest
// of them. The repo is only read. A changed page file changes MANIFEST, which the parity tests use to
// know the golden screenshots must be taken again.
// What 1.8 changes or adds (1.7 files are never edited):
//   nova-next/pages/<path>   a page file of 1.8's own; it replaces the repo's file of the same path
//   PATCHES                  a small edit to a repo file, made here; the build stops if the text it
//                            replaces isn't there exactly once (the 1.7 file changed: look again)
use std::{env, fmt::Write as _, fs, path::{Path, PathBuf}};

use sha2::{Digest, Sha256};

// (folder, extensions) served under https://nova.island/<path>
const SERVED: &[(&str, &[&str])] = &[
    ("", &["html", "css", "js"]),
    ("views", &["js"]),
    ("prefs", &["html", "css", "js"]),
    ("prefs/apps", &["png"]),
    ("mini", &["html", "css", "js"]),
];
// single files outside those folders
const EXTRA: &[&str] = &["build/icon.png", "build/icon.ico", "plugins-catalog.json"];
// never served: the preload files run as the bridge (PRELOAD_*), not as pages
const SKIP: &[&str] = &["preload.js", "prefs/preload.js", "mini/preload.js", "nova.js", "apps.js", "browser-downloads.js",
    "calendar.js", "downloads.js", "features.js", "log.js", "mini.js", "network.js", "news.js", "plugins.js", "prayer.js",
    "prefs-window.js", "privacy.js", "settings.js", "shelf.js", "signing.js", "smartclip.js", "system.js", "updater.js"];

const OVERLAY: &str = "nova-next/pages";
// preload files in the overlay: bridges, not pages
const OVERLAY_PRELOADS: &[&str] = &["psalms/preload.js", "tasks/preload.js"];
const PATCHES: &[(&str, &str, &str)] = &[
    // Astro Island Control Center labels (presentation only; IDs and behavior stay unchanged).
    ("prefs/index.html", "><svg viewBox=\"0 0 24 24\"><path d=\"M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71\"/><path d=\"M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71\"/></svg>Connections</a>", "><svg viewBox=\"0 0 24 24\"><path d=\"M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71\"/><path d=\"M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71\"/></svg>Link</a>"),
    ("prefs/index.html", "><svg viewBox=\"0 0 24 24\"><path d=\"M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z\"/></svg>Support</a>", "><svg viewBox=\"0 0 24 24\"><path d=\"M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z\"/></svg>About</a>"),
    ("prefs/index.html", "<h1>Connections</h1>", "<h1>Link</h1>"),
    // Astro Island: independent product identity, layered over the upstream pages.
    ("prefs/index.html", "<title>Astro Island Settings</title>", "<title>Astro Island Control Center</title>"),
    // the island's own styles in 1.8 (style-2.css), after 1.7's
    ("index.html", "  <link rel=\"stylesheet\" href=\"style.css\">\n", "  <link rel=\"stylesheet\" href=\"style.css\">\n  <link rel=\"stylesheet\" href=\"style-2.css\">\n  <link rel=\"stylesheet\" href=\"astro-brand.css\">\n"),
    // the Psalms window and the island player's state for it, and opening the app of a
    // notification (1.8)
    (
        "preload.js",
        "  pluginSet: (id, key, value) => ipcRenderer.send('plugin-setting', id, key, value),\n",
        "  pluginSet: (id, key, value) => ipcRenderer.send('plugin-setting', id, key, value),\n  psalmsOpen: () => ipcRenderer.send('psalms-open'),\n  appNotifyOpen: (id) => ipcRenderer.send('app-notify-open', id),\n  psalmsNow: (s) => ipcRenderer.send('psalms-now', s),\n  psalmsList: () => ipcRenderer.invoke('psalms-list'),\n  psalmsText: (n) => ipcRenderer.invoke('psalms-text', n),\n  psalmsSource: (n) => ipcRenderer.send('psalms-source', n),\n  onPsalmsPlay: on('psalms-play'),\n  onPsalmsControl: on('psalms-control'),\n",
    ),
    // other apps' notifications on the island, off by default (1.8)
    (
        "prefs/index.html",
        "<label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><rect x=\"9\" y=\"3\" width=\"6\" height=\"11\" rx=\"3\"/><path d=\"M5 11a7 7 0 0 0 14 0M12 18v3\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Mic &amp; camera dots</b></span><small>Dots while your mic or camera is on</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"privacyDots\"></label>\n",
        "<label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><rect x=\"9\" y=\"3\" width=\"6\" height=\"11\" rx=\"3\"/><path d=\"M5 11a7 7 0 0 0 14 0M12 18v3\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Mic &amp; camera dots</b></span><small>Dots while your mic or camera is on</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"privacyDots\"></label>\n            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9M10.3 21a1.94 1.94 0 0 0 3.4 0\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>App notifications on the island</b></span><small>WhatsApp, Telegram and other apps. Turn off Windows' own banners to see each one once</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"appNotify\"></label>\n",
    ),
    // Apps tab: the open apps first (1.8)
    (
        "prefs/index.html",
        "            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"m6 6 8 6-8 6Z\"/><path d=\"M18 6v12\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>New track card</b></span><small>A card when a new track starts</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"trackPeek\"></label>\n            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M11 5 6 9H3v6h3l5 4Z\"/><path d=\"m16 9 5 6M21 9l-5 6\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Mute ads automatically</b></span><small>Best-effort: mutes the browser during likely ads. It can guess wrong, muting a real clip or missing an ad</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"autoMuteAds\"></label>\n            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><rect x=\"3\" y=\"4\" width=\"18\" height=\"16\" rx=\"2\"/><circle cx=\"9\" cy=\"10\" r=\"1.6\"/><path d=\"m4 18 5-5 3 3 3-3 5 5\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Artwork background (experimental)</b></span><small>Tints the island background with colours from the album art</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"artworkBg\"></label>\n          </div>\n        </div>\n",
        "            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"m6 6 8 6-8 6Z\"/><path d=\"M18 6v12\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>New track card</b></span><small>A card when a new track starts</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"trackPeek\"></label>\n            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M11 5 6 9H3v6h3l5 4Z\"/><path d=\"m16 9 5 6M21 9l-5 6\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Mute ads automatically</b></span><small>Best-effort: mutes the browser during likely ads. It can guess wrong, muting a real clip or missing an ad</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"autoMuteAds\"></label>\n            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><rect x=\"3\" y=\"4\" width=\"18\" height=\"16\" rx=\"2\"/><circle cx=\"9\" cy=\"10\" r=\"1.6\"/><path d=\"m4 18 5-5 3 3 3-3 5 5\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Artwork background (experimental)</b></span><small>Tints the island background with colours from the album art</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"artworkBg\"></label>\n          </div>\n        </div>\n        <div class=\"group\">\n          <h2>Apps</h2>\n          <div class=\"card\">\n            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><rect x=\"3\" y=\"3\" width=\"7\" height=\"7\" rx=\"1.5\"/><rect x=\"14\" y=\"3\" width=\"7\" height=\"7\" rx=\"1.5\"/><rect x=\"3\" y=\"14\" width=\"7\" height=\"7\" rx=\"1.5\"/><rect x=\"14\" y=\"14\" width=\"7\" height=\"7\" rx=\"1.5\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Open apps first</b></span><small>Apps with a window open come first in the Apps tab</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"appsRunningFirst\"></label>\n          </div>\n        </div>\n",
    ),
    // Settings: its own 1.8 styles, and Telegram beside Facebook (1.8)
    ("prefs/index.html", "  <link rel=\"stylesheet\" href=\"prefs.css\">
", "  <link rel=\"stylesheet\" href=\"prefs.css\">
  <link rel=\"stylesheet\" href=\"prefs-2.css\">
  <link rel=\"stylesheet\" href=\"astro-brand.css\">
"),
    (
        "prefs/index.html",
        "      <button class=\"side-social\" data-support=\"facebook\" title=\"facebook.com/nova4kit\">
        <svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M14 8.5V6.8c0-.8.2-1.3 1.4-1.3H17V2.6A21 21 0 0 0 14.6 2.5C12.2 2.5 10.6 4 10.6 6.6v1.9H8v3.2h2.6V21.5H14v-9.8h2.6l.4-3.2H14Z\"/></svg>
        <span>Astro Island on Facebook</span>
      </button>
",
        "      <div class=\"side-socials\">
      <button class=\"side-social\" data-support=\"facebook\" title=\"facebook.com/nova4kit\">
        <svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M14 8.5V6.8c0-.8.2-1.3 1.4-1.3H17V2.6A21 21 0 0 0 14.6 2.5C12.2 2.5 10.6 4 10.6 6.6v1.9H8v3.2h2.6V21.5H14v-9.8h2.6l.4-3.2H14Z\"/></svg>
        <span>Facebook</span>
      </button>
      <button class=\"side-social tg\" data-support=\"telegram\" title=\"t.me/nova4apps\">
        <svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M21.4 3.7 2.9 10.9c-1.2.5-1.2 1.2-.2 1.5l4.7 1.5 1.8 5.5c.2.6.4.9.9.9.4 0 .6-.2.9-.5l2.3-2.2 4.8 3.5c.9.5 1.5.2 1.7-.8l3.2-15c.3-1.3-.5-1.9-1.6-1.6Zm-11.9 11-.4 3.6-1.4-4.6L18 7.3l-8.5 7.4Z\"/></svg>
        <span>Telegram</span>
      </button>
      </div>
",
    ),
    // Cards and scenes (water, focus) that never left (1.8.1): hovering pauses their
    // countdown, and a card that opened under a mouse resting there (the browser's tabs) counted
    // as hovered, so it stayed until the mouse moved. Now only a mouse that moved since the card
    // came pauses it. scene.js keeps the record for both.
    (
        "views/scene.js",
        "  let lastTick = Date.now();\n",
        r#"  let lastTick = Date.now();
  let shownAt = 0;
  // the mouse's last real move over the island: synthetic moves (the window starting to take
  // the mouse under a cursor that stands still) repeat the last point and don't count
  let lastPt = null;
  let movedAt = 0;
  document.addEventListener('mousemove', (e) => {
    const p = [e.screenX, e.screenY];
    if (lastPt && Math.hypot(p[0] - lastPt[0], p[1] - lastPt[1]) > 3) movedAt = Date.now();
    lastPt = p;
  }, { passive: true });
  // a new card starts from where the mouse is now
  window.addEventListener('island:mode', () => { lastPt = null; });
  window.mouseMovedSince = (t) => movedAt >= t;
"#,
    ),
    ("views/scene.js", "    state.sceneUntil = Date.now() + total;\n", "    state.sceneUntil = Date.now() + total;\n    shownAt = Date.now();\n"),
    // Settings › Plugins: Tasks gets its own icon (1.7 had one icon for every plugin)
    (
        "prefs/prefs.js",
        "<span class=\"plug-ico\">${PLUG_ICON}</span>",
        "<span class=\"plug-ico${p.kind === 'tasks' || p.id === 'tasks' ? ' tasks' : ''}\">${p.kind === 'tasks' || p.id === 'tasks' ? '<svg viewBox=\"0 0 24 24\"><rect x=\"3\" y=\"3\" width=\"18\" height=\"18\" rx=\"5\"/><path d=\"m8 12.5 3 3 5-6\"/></svg>' : PLUG_ICON}</span>",
    ),
    // Tasks on the island (1.8.3): a tab after Timer while the plugin is on, its view, its script
    (
        "index.html",
        "            <button role=\"tab\" data-tab=\"system\" class=\"tab\" aria-label=\"System\">",
        "            <button role=\"tab\" data-tab=\"tasks\" class=\"tab\" aria-label=\"Tasks\" hidden>\n              <svg class=\"s\" viewBox=\"0 0 24 24\"><rect x=\"3\" y=\"3\" width=\"18\" height=\"18\" rx=\"5\"/><path d=\"m8 12.5 3 3 5-6\"/></svg><span>Tasks</span><i class=\"badge\" id=\"tasks-badge\"></i>\n            </button>\n            <button role=\"tab\" data-tab=\"system\" class=\"tab\" aria-label=\"System\">",
    ),
    (
        "index.html",
        "        <section id=\"v-system\" class=\"view\" role=\"tabpanel\">",
        "        <section id=\"v-tasks\" class=\"view\" role=\"tabpanel\">\n          <div class=\"tk\">\n            <div class=\"tk-head\">\n              <b>Tasks</b><span class=\"sub\" id=\"tk-count\"></span>\n              <button class=\"pill small\" id=\"tk-open\">Open</button>\n            </div>\n            <div class=\"tk-list\" id=\"tk-list\"></div>\n          </div>\n        </section>\n        <section id=\"v-system\" class=\"view\" role=\"tabpanel\">",
    ),
    ("index.html", "  <script src=\"views/psalms.js\"></script>\n", "  <script src=\"views/psalms.js\"></script>\n  <script src=\"views/tasks.js\"></script>\n"),
    ("renderer.js", "t === 'psalms' ? false : ", "t === 'psalms' ? false : t === 'tasks' ? !state.tasksTab : "),
    // Tasks (1.8.3): the island's list, finishing one, snoozing a reminder, opening the window
    (
        "preload.js",
        "  onShelf: on('shelf'),\n",
        "  onShelf: on('shelf'),\n  onTasks: on('tasks'),\n  onTaskDue: on('task-due'),\n  tasksList: () => ipcRenderer.invoke('tasks-list'),\n  taskDone: (id, done) => ipcRenderer.send('tasks-done', id, done),\n  taskSnooze: (id, minutes) => ipcRenderer.send('tasks-snooze', id, minutes),\n  tasksOpen: () => ipcRenderer.send('tasks-open'),\n",
    ),
    // Clipboard (1.8.3): a clip's whole text, and pinning one (views/system.js in the overlay)
    (
        "preload.js",
        "    clearClips: () => ipcRenderer.send('clip-clear'),\n",
        "    clearClips: () => ipcRenderer.send('clip-clear'),\n    clipFull: (i) => ipcRenderer.invoke('clip-full', i),\n    pinClip: (i, on) => ipcRenderer.send('clip-pin', i, on),\n",
    ),
    // (1.8.4) the early part of the Arabic layer, in <head>: right to left and hidden until the
    // Arabic is in place, so English doesn't flash first (pages/prefs/i18n-early.js)
    ("prefs/index.html", "  <link rel=\"stylesheet\" href=\"prefs-2.css\">
", "  <link rel=\"stylesheet\" href=\"prefs-2.css\">
  <script src=\"i18n-early.js\"></script>
"),
    ("prefs/index.html", "<small>Kept in memory only</small>", "<small>Saved on this PC only, never uploaded; clear it any time</small>"),
    // Desktop widgets (1.8): Settings › Widgets, after Island, the panel for the desktop's widgets
    // (pages/prefs/widgets.js fills it; the widgets themselves are native, nova-render)
    (
        "prefs/index.html",
        "      <a href=\"#themes-page\" data-page=\"themes-page\">",
        "      <a href=\"#widgets\" data-page=\"widgets\"><svg viewBox=\"0 0 24 24\"><rect x=\"3\" y=\"3\" width=\"18\" height=\"8\" rx=\"2.5\"/><rect x=\"3\" y=\"13\" width=\"8\" height=\"8\" rx=\"2.5\"/><rect x=\"13\" y=\"13\" width=\"8\" height=\"8\" rx=\"2.5\"/></svg>Widgets</a>\n      <a href=\"#themes-page\" data-page=\"themes-page\">",
    ),
    (
        "prefs/index.html",
        "      <section id=\"themes-page\" class=\"page\">\n",
        "      <section id=\"widgets\" class=\"page\">\n        <h1>Widgets</h1>\n        <div class=\"group\">\n          <div class=\"card\">\n            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><rect x=\"3\" y=\"3\" width=\"18\" height=\"8\" rx=\"2.5\"/><rect x=\"3\" y=\"13\" width=\"8\" height=\"8\" rx=\"2.5\"/><rect x=\"13\" y=\"13\" width=\"8\" height=\"8\" rx=\"2.5\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Show widgets on the desktop</b></span><small>Click a widget below to put it on your desktop. Drag it there to place it; right-click it for more</small></div><input type=\"checkbox\" class=\"sw\" id=\"wg-on\"></label>\n          </div>\n        </div>\n        <div class=\"group\">\n          <h2>On your desktop</h2>\n          <div class=\"card\" id=\"wg-now\"></div>\n        </div>\n        <div class=\"group\">\n          <h2>Add a widget</h2>\n          <div class=\"wg-gallery\" id=\"wg-gallery\"></div>\n        </div>\n        <div class=\"group\">\n          <h2>Add a ready group</h2>\n          <div class=\"wg-gallery\" id=\"wg-groups\"></div>\n        </div>\n        <div class=\"group\">\n          <div class=\"card\">\n            <div class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M3 12a9 9 0 1 0 3-6.7\"/><path d=\"M3 4v5h5\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Put them back in place</b></span><small>Every widget to the first clear place from the top-right corner of the screen</small></div><button class=\"btn\" id=\"wg-reset\">Reset places</button></div>\n          </div>\n        </div>\n      </section>\n      <section id=\"themes-page\" class=\"page\">\n",
    ),
    ("prefs/index.html", "  <script src=\"prefs.js\"></script>\n", "  <script src=\"prefs.js\"></script>\n  <script src=\"widgets.js\"></script>\n"),
    (
        "prefs/preload.js",
        "  onGeneral: on('general'),\n",
        "  onGeneral: on('general'),\n  widgets: () => ipcRenderer.invoke('widgets-get'),\n  doWidgets: (action) => ipcRenderer.invoke('widgets-do', action),\n  onWidgets: on('widgets'),\n",
    ),
    // The island's timer (1.8): any length (− and + beside Start) and a 30-second alarm at the
    // end, until the island is touched (pages/views/timer-plus.js); each end calls it
    ("index.html", "  <script src=\"views/ready.js\"></script>\n", "  <script src=\"views/timer-plus.js\"></script>\n  <script src=\"views/ready.js\"></script>\n"),
    (
        "renderer.js",
        "    showToast('done', 'Timer Done', '', 0, 4000);\n    island.classList.add('alert');\n    setTimeout(() => island.classList.remove('alert'), 1000);\n    beep();\n",
        "    showToast('done', 'Timer Done', '', 0, window.timerAlarmMs || 4000);\n    if (window.timerAlarm) window.timerAlarm(beep); else beep();\n",
    ),
    (
        "renderer.js",
        "      showToast('done', 'Break over', 'Focus', 0, 9000);\n      state.toastAction = () => startPhase('focus');\n      beep();\n",
        "      showToast('done', 'Break over', 'Focus', 0, window.timerAlarmMs || 9000);\n      state.toastAction = () => startPhase('focus');\n      if (window.timerAlarm) window.timerAlarm(beep); else beep();\n",
    ),
    (
        "renderer.js",
        "      playTones([[0, 784], [0.2, 988]], { peak: 0.2, decay: 0.6 });\n",
        "      const done = () => playTones([[0, 784], [0.2, 988]], { peak: 0.2, decay: 0.6 });\n      if (window.timerAlarm) window.timerAlarm(done); else done();\n",
    ),
    // Updates that can't be missed (1.8.6): Settings' bar at the top of every page with "Update
    // now" (pages/prefs/update-bar.js), and the island's way to hear it (pages/views/update.js)
    ("prefs/index.html", "  <script src=\"widgets.js\"></script>\n", "  <script src=\"widgets.js\"></script>\n  <script src=\"update-bar.js\"></script>\n  <script src=\"update-check.js\"></script>\n"),
    // Settings › General › Check for updates (1.8.6), under Auto-update (pages/prefs/update-check.js)
    (
        "prefs/index.html",
        "            <label class=\"row\" id=\"update-row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M21 12a9 9 0 1 1-2.6-6.4\"/><path d=\"M21 3v6h-6\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Auto-update</b></span><small>New versions install on their own</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"autoUpdate\"></label>\n",
        "            <label class=\"row\" id=\"update-row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M21 12a9 9 0 1 1-2.6-6.4\"/><path d=\"M21 3v6h-6\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Auto-update</b></span><small>New versions install on their own</small></div><input type=\"checkbox\" class=\"sw\" data-feature=\"autoUpdate\"></label>\n            <div class=\"row\" id=\"update-check-row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M12 3v11M7 10l5 5 5-5\"/><path d=\"M3 17v2a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-2\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Check for updates</b></span><small id=\"upd-status\"><span class=\"upd-msg\">Version</span> <span class=\"upd-ver\" data-no-i18n></span></small></div><button class=\"btn\" id=\"upd-check\">Check now</button></div>\n",
    ),
    (
        "prefs/preload.js",
        "  onWidgets: on('widgets'),\n",
        "  onWidgets: on('widgets'),\n  updateState: () => ipcRenderer.invoke('update-state'),\n  updateNow: () => ipcRenderer.send('update-now'),\n  onUpdate: on('update'),\n  checkUpdates: () => ipcRenderer.send('update-check'),\n  onUpdateCheck: on('update-check'),\n",
    ),
    ("preload.js", "  onUpdate: on('update'),\n", "  onUpdate: on('update'),\n  onUpdateNow: on('update-now'),\n"),
    // Copy the card (1.8.6): a button beside the card's close one (pages/views/card-copy.js)
    (
        "index.html",
        "          <button class=\"rm-x\" id=\"rm-close\" aria-label=\"Close\" title=\"Close\"><svg class=\"s\" viewBox=\"0 0 24 24\"><path d=\"M18 6 6 18M6 6l12 12\"/></svg></button>\n",
        "          <span class=\"rm-tools\">\n            <button class=\"rm-x rm-copy\" id=\"rm-copy\" aria-label=\"Copy\" title=\"Copy\"><svg class=\"s\" viewBox=\"0 0 24 24\"><rect x=\"8\" y=\"8\" width=\"12\" height=\"12\" rx=\"2.5\"/><path d=\"M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2\"/></svg></button>\n            <button class=\"rm-x\" id=\"rm-close\" aria-label=\"Close\" title=\"Close\"><svg class=\"s\" viewBox=\"0 0 24 24\"><path d=\"M18 6 6 18M6 6l12 12\"/></svg></button>\n          </span>\n",
    ),
    ("index.html", "  <script src=\"views/timer-plus.js\"></script>\n", "  <script src=\"views/timer-plus.js\"></script>\n  <script src=\"views/card-copy.js\"></script>\n"),
    ("preload.js", "  onUpdateNow: on('update-now'),\n", "  onUpdateNow: on('update-now'),\n  copyText: (t) => ipcRenderer.send('copy-text', t),\n"),
    // Settings in Arabic (1.8.3): the language at the top of General, and the layer that puts the
    // Arabic over the page (pages/prefs/prefs-i18n.js), after prefs.js has filled it
    (
        "prefs/index.html",
        "            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z\"/><circle cx=\"12\" cy=\"12\" r=\"3\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Show island</b></span><small>The island at the top of your screen</small></div><input type=\"checkbox\" class=\"sw\" data-general=\"shown\"></label>\n",
        "            <div class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M4 6h9M8.5 4v2c0 4-2.5 7-5.5 8.5M6 9c1.5 2.5 4 4.5 7 5.5\"/><path d=\"m13 20 4-9 4 9M14.5 16.5h5\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Language</b></span><small>The language of this Settings window</small></div>\n              <div class=\"seg\" role=\"radiogroup\" aria-label=\"Language\" data-no-i18n>\n                <button role=\"radio\" data-lang=\"en\" lang=\"en\">English</button>\n                <button role=\"radio\" data-lang=\"ar\" lang=\"ar\">العربية</button>\n              </div>\n            </div>\n            <label class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z\"/><circle cx=\"12\" cy=\"12\" r=\"3\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Show island</b></span><small>The island at the top of your screen</small></div><input type=\"checkbox\" class=\"sw\" data-general=\"shown\"></label>\n",
    ),
    ("prefs/index.html", "  <script src=\"prefs.js\"></script>\n", "  <script src=\"prefs.js\"></script>\n  <script src=\"prefs-i18n.js\"></script>\n"),
    // Water, spaced as set (1.8.1): a reminder closed or left to time out came back 15 minutes
    // later, so an ignored one showed four times an hour. Now the next one always waits the full
    // interval from Settings, and none come once the day's goal is reached.
    (
        "views/water.js",
        "      onClose: () => { activeMs = Math.max(0, everyMs() - SNOOZE_MS); },\n",
        "      onClose: () => { activeMs = 0; },\n",
    ),
    (
        "views/water.js",
        "    if (activeMs < everyMs()) return;\n",
        "    if (activeMs < everyMs()) return;\n    if (load() >= goal()) { activeMs = 0; return; } // the day's goal is reached: no more today\n",
    ),
    // A scene's card with no scene (1.8.1): the card shows one frame after the scene starts, and
    // when the page wasn't drawing (the island hidden or paused) the scene could end first; the
    // late frame then showed the card for good, its bar full, over whatever came next.
    // Now the frame shows it only for its own scene, and the timer takes away any card left over.
    (
        "views/scene.js",
        "    requestAnimationFrame(() => card.classList.add('on'));\n",
        "    requestAnimationFrame(() => { if (current === s) card.classList.add('on'); });\n",
    ),
    (
        "views/scene.js",
        "    lastTick = now;\n    if (!current) return;\n",
        "    lastTick = now;\n    if (!current) {\n      if (card.classList.contains('on')) card.classList.remove('on');\n      return;\n    }\n",
    ),
    ("views/scene.js", "    if (state.hover) state.sceneUntil += dt;\n", "    if (state.hover && window.mouseMovedSince(shownAt)) state.sceneUntil += dt;\n"),
    ("views/card.js", "    state.reminderUntil = Date.now() + total;\n", "    state.reminderUntil = Date.now() + total;\n    shownAt = Date.now();\n"),
    ("views/card.js", "  let lastTick = Date.now();\n", "  let lastTick = Date.now();\n  let shownAt = 0;\n"),
    (
        "views/card.js",
        "    const reading = state.hover && lastMode === 'reminder';\n",
        "    const reading = state.hover && lastMode === 'reminder' && (window.mouseMovedSince?.(shownAt) ?? true);\n",
    ),
    // Time format (1.8): 12 or 24 hours, in General under the orientation. pages/time-format.js
    // makes every time the island and Settings write follow it; the widgets read it too.
    ("index.html", "  <script src=\"renderer.js\"></script>\n", "  <script src=\"time-format.js\"></script>\n  <script src=\"renderer.js\"></script>\n"),
    (
        "prefs/index.html",
        "            <div class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M3 12h18M12 3a15 15 0 0 1 0 18M12 3a15 15 0 0 0 0 18\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>In the browser</b></span><small id=\"browser-hint\"></small></div>\n              <div class=\"seg\" role=\"radiogroup\" aria-label=\"In the browser\">\n                <button role=\"radio\" data-browser=\"addr\">Address bar</button>\n                <button role=\"radio\" data-browser=\"stay\">Stay in place</button>\n              </div>\n            </div>\n",
        "            <div class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 7v5l3 2\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>Time format</b></span><small>How times are written on the island</small></div>\n              <div class=\"seg\" role=\"radiogroup\" aria-label=\"Time format\">\n                <button role=\"radio\" data-clock=\"12\">12-hour</button>\n                <button role=\"radio\" data-clock=\"24\">24-hour</button>\n              </div>\n            </div>\n            <div class=\"row\"><span class=\"row-ico\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M3 12h18M12 3a15 15 0 0 1 0 18M12 3a15 15 0 0 0 0 18\"/></svg></span><div class=\"txt\"><span class=\"row-title\"><b>In the browser</b></span><small id=\"browser-hint\"></small></div>\n              <div class=\"seg\" role=\"radiogroup\" aria-label=\"In the browser\">\n                <button role=\"radio\" data-browser=\"addr\">Address bar</button>\n                <button role=\"radio\" data-browser=\"stay\">Stay in place</button>\n              </div>\n            </div>\n",
    ),
    ("prefs/index.html", "  <script src=\"prefs.js\"></script>\n  <script src=\"prefs-i18n.js\"></script>\n", "  <script src=\"../time-format.js\"></script>\n  <script src=\"prefs.js\"></script>\n  <script src=\"prefs-i18n.js\"></script>\n"),
    // Nova's eyes: after the cursor has stayed right by the island 2 s (1.7: 3 s). 1.8.6 waited
    // 10 s, but its reach was a wide band over the browser's tabs, so they still came up with
    // nobody near; 1.8.7 measures from the island's edge (core.rs NEAR_EDGE_PX). The light
    // island's own rule said the same.
    ("views/nova.js", "  const DWELL_MS = 3000;\n", "  const DWELL_MS = 2000;\n"),
    // ...and when each of the page's own timers is next due, so the sleeping page wakes for it
    ("views/water.js", "  const everyMs = () => (state.features.waterEvery || 60) * 60e3;\n", "  const everyMs = () => (state.features.waterEvery || 60) * 60e3;\n  window.waterDueIn = () => (feat('water') ? everyMs() - activeMs : Infinity);\n"),
    ("views/companion.js", "  setInterval(flush, 1000);\n", "  setInterval(flush, 1000);\n  window.careDueAt = () => (feat('wellbeing') ? activeSince + WORK_MS : Infinity);\n"),
    (
        "views/calendar.js",
        "  bridge.onCalendar(update);\n",
        "  window.meetingNextNotice = () => {\n    if (!feat('meetings')) return Infinity;\n    const now = Date.now();\n    let at = Infinity;\n    for (const ev of events) for (const t of [...NOTICE_MIN.map((m) => ev.start - m * 60000), ev.start, ev.start - 3 * 3600e3, ev.end]) if (t > now - 1000) at = Math.min(at, t);\n    return at;\n  };\n  window.meetingSlide = () => {\n    const now = Date.now();\n    const next = feat('meetings') ? events.find((e) => e.end > now) : null;\n    return next ? { title: next.title, start: next.start, end: next.end } : null;\n  };\n  bridge.onCalendar(update);\n",
    ),
    // (1.8.7) Madar: graphite and mint, a solid theme (its island details are in style-2.css)
    (
        "themes.css",
        "  --th-prev: #0b0f0c;\n}\n",
        "  --th-prev: #0b0f0c;\n}\n[data-theme=\"madar\"] {\n  --th-bg: linear-gradient(180deg, #1d2026, #16181d);\n  --th-deco: radial-gradient(70% 120% at 85% -40%, rgba(147, 228, 200, .07), transparent 70%);\n  --th-line: rgba(255, 255, 255, .13); --th-line-w: 1px;\n  --th-text: #f2f4f6; --th-soft: rgba(214, 220, 226, .66); --th-hi: #93e4c8;\n  --th-prev: #15171b;\n}\n",
    ),
    ("prefs/prefs.js", "  ['retro', 'Retro', 'Pixel green'],\n", "  ['retro', 'Retro', 'Pixel green'],\n  ['madar', 'Madar', 'Graphite and mint'],\n"),
    // Liquid Glass, two ways (island details in style-2.css): "liquid" is a frosted look painted
    // on an opaque surface - no --th-glass, so no screen capture, and it keeps its look with
    // Remove blur / the battery saver on. "liquid-live" is the real see-through one: --th-glass
    // over the captured, blurred backdrop (#bd), with a much clearer tint than Original and
    // --th-solid (the same painted look) for while a recorder runs or blur is removed.
    // Not DWM acrylic / a system backdrop: those frost the whole 640x320 window rectangle, not
    // the pill inside it (see island.rs), so the capture is the only shaped blur there is.
    (
        "themes.css",
        "  --th-prev: #15171b;\n}\n",
        r##"  --th-prev: #15171b;
}
[data-theme="liquid"] {
  --th-bg:
    radial-gradient(90% 160% at 18% -40%, rgba(190, 225, 255, .5), transparent 60%),
    radial-gradient(70% 140% at 88% 120%, rgba(167, 139, 250, .38), transparent 65%),
    linear-gradient(180deg, #454e63, #2b3142 55%, #222735);
  --th-deco:
    linear-gradient(115deg, transparent 32%, rgba(255, 255, 255, .16) 44%, rgba(255, 255, 255, .04) 52%, transparent 62%),
    linear-gradient(180deg, rgba(255, 255, 255, .26), rgba(255, 255, 255, .05) 40%, transparent 55%),
    radial-gradient(80% 60% at 50% 118%, rgba(165, 216, 255, .22), transparent 70%);
  --th-line: rgba(255, 255, 255, .55); --th-line-w: 1px;
  --th-text: #fff; --th-soft: rgba(235, 244, 255, .8); --th-hi: #a5d8ff;
  --th-prev: #39415a;
}
[data-theme="liquid-live"] {
  --th-glass: 1;
  --th-tint: rgba(18, 22, 34, .34); --th-tint-strong: rgba(14, 18, 30, .58);
  --th-deco:
    linear-gradient(115deg, transparent 32%, rgba(255, 255, 255, .13) 44%, rgba(255, 255, 255, .03) 52%, transparent 62%),
    linear-gradient(180deg, rgba(255, 255, 255, .2), rgba(255, 255, 255, .04) 40%, transparent 55%),
    radial-gradient(80% 60% at 50% 118%, rgba(165, 216, 255, .16), transparent 70%);
  --th-line: rgba(255, 255, 255, .6); --th-line-w: 1px;
  --th-text: #fff; --th-soft: rgba(235, 244, 255, .85); --th-hi: #a5d8ff;
  --th-solid:
    radial-gradient(90% 160% at 18% -40%, rgba(190, 225, 255, .5), transparent 60%),
    radial-gradient(70% 140% at 88% 120%, rgba(167, 139, 250, .38), transparent 65%),
    linear-gradient(180deg, #454e63, #2b3142 55%, #222735);
  --th-prev: #2e3a52;
}
"##,
    ),
    (
        "prefs/prefs.js",
        "  ['madar', 'Madar', 'Graphite and mint'],\n",
        "  ['madar', 'Madar', 'Graphite and mint'],\n  ['liquid', 'Liquid Glass', 'Frosted look, no screen capture'],\n  ['liquid-live', 'Liquid Glass Live', 'Real see-through blur'],\n",
    ),
    // the live one captures the screen, so it gets no "Lighter" badge in the gallery
    ("prefs/prefs.js", "const GLASS_THEMES = ['original', 'outline', 'snow'];", "const GLASS_THEMES = ['original', 'outline', 'snow', 'liquid-live'];"),
    // (1.8.7) Settings › In the browser: a third choice, a thin line over the tabs
    ("prefs/index.html", "                <button role=\"radio\" data-browser=\"stay\">Stay in place</button>\n", "                <button role=\"radio\" data-browser=\"stay\">Stay in place</button>\n                <button role=\"radio\" data-browser=\"line\">Thin line</button>\n"),
    ("prefs/prefs.js", "String((b.dataset.browser === 'addr') === !!f.addrIsland)", "String(b.dataset.browser === (f.addrIsland ? 'addr' : f.browserLine ? 'line' : 'stay'))"),
    ("prefs/prefs.js", "  $('#browser-hint').textContent = f.addrIsland\n    ? 'Moves into the address bar, from its default place at the top'\n    : 'Stays where it is; clicks go to the tabs below';\n", "  $('#browser-hint').textContent = f.addrIsland\n    ? 'Moves into the address bar, from its default place at the top'\n    : f.browserLine\n      ? 'A thin line over the tabs; point at it to open the island'\n      : 'Stays where it is; clicks go to the tabs below';\n"),
    ("prefs/prefs.js", "  api.setFeatures({ addrIsland: b.dataset.browser === 'addr' });\n", "  api.setFeatures({ addrIsland: b.dataset.browser === 'addr', browserLine: b.dataset.browser === 'line' });\n"),
    // ...and the line a little longer and thicker than the address bar's was, so it is seen
    ("renderer.js", "[w, h] = anchor.addr === 'line' ? [90, 3] : [anchor.sw, anchor.sh];", "[w, h] = anchor.addr === 'line' ? [120, 4] : [anchor.sw, anchor.sh];"),
    // The taskbar strip's switch is the Taskbar view row in prefs/index.html (Island › Collapsed)
    // (1.8.7) the taskbar strip on and the island closed (the strip shows only then,
    // nova-app/src/taskbar.rs): a Bible-verse card shows over the strip instead of the island.
    // Opened, pinned, a card/scene already up, or the island hidden (full screen, menu): the
    // card stays the island's, as do companion cards, with their own HTML.
    ("preload.js", "  copyText: (t) => ipcRenderer.send('copy-text', t),\n", "  copyText: (t) => ipcRenderer.send('copy-text', t),\n  stripCard: (c) => ipcRenderer.send('strip-card', c),\n"),
    ("views/card.js", "  function show(item) {\n    // Gaming › Quiet play: alerts are silenced while a game is in front\n    // (a verse asked for by hand still shows: it carries actions)\n    if (window.__gamingQuiet && !item.actions?.length) return;\n    // a new card replaces", "  function show(item) {\n    // Gaming › Quiet play: alerts are silenced while a game is in front\n    // (a verse asked for by hand still shows: it carries actions)\n    if (window.__gamingQuiet && !item.actions?.length) return;\n    if (item.html == null && feat('taskbarStrip') && state.visible && !state.hover && !state.pinned && lastMode !== 'reminder' && lastMode !== 'scene' && bridge.stripCard) {\n      bridge.stripCard({ name: item.badge || '', text: item.text, ref: item.ref || '', ms: item.ms || 15000 });\n      return;\n    }\n    // a new card replaces"),
    // (1.8.7) simpler Settings: the companion page goes (its features stay on, see nova-core
    // features.rs FIXED_ON); the water reminder moves to Alerts & Privacy, before Privacy
    ("prefs/index.html", r##"      <a href="#companion" data-page="companion"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2M9 9h.01M15 9h.01"/></svg>Companion</a>
"##, ""),
    ("prefs/index.html", r##"      <!-- COMPANION -->
      <section id="companion" class="page">
        <h1>Companion</h1>
        <div class="group">
          <h2>Astro</h2>
          <div class="card">
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2M9 9h.01M15 9h.01"/></svg></span><div class="txt"><span class="row-title"><b>Eyes</b></span><small>Astro's eyes on the island</small></div><input type="checkbox" class="sw" data-feature="novaEyes"></label>
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5"/><circle cx="12" cy="12" r="1"/></svg></span><div class="txt"><span class="row-title"><b>Focus sessions</b></span><small>Timed focus sessions with Astro</small></div><input type="checkbox" class="sw" data-feature="novaFocus"></label>
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8Z"/><path d="M19 15l.9 2.6 2.6.9-2.6.9L19 22l-.9-2.6-2.6-.9 2.6-.9Z"/></svg></span><div class="txt"><span class="row-title"><b>Celebrations</b></span><small>Little celebrations on the island</small></div><input type="checkbox" class="sw" data-feature="celebrate"></label>
          </div>
        </div>
        <div class="group">
          <h2>Moments</h2>
          <div class="card">
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M6 18a6 6 0 0 1 12 0"/><path d="M12 6V3M5.6 8.6 3.5 6.5M18.4 8.6l2.1-2.1M2 21h20"/></svg></span><div class="txt"><span class="row-title"><b>Morning brief</b></span><small>A short brief to start your day</small></div><input type="checkbox" class="sw" data-feature="morningBrief"></label>
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="m3 11 9-8 9 8"/><path d="M5 10v10h14V10"/></svg></span><div class="txt"><span class="row-title"><b>Welcome back</b></span><small>A greeting when you return</small></div><input type="checkbox" class="sw" data-feature="welcomeBack"></label>
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M4 9h13v6a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5Z"/><path d="M17 10h2a2.5 2.5 0 0 1 0 5h-2M7 5c0-1 1-1 1-2M11 5c0-1 1-1 1-2"/></svg></span><div class="txt"><span class="row-title"><b>Break reminders</b></span><small>A nudge to rest while you work</small></div><input type="checkbox" class="sw" data-feature="wellbeing"></label>
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M2.5 9a15 15 0 0 1 19 0M5.5 12.5a10 10 0 0 1 13 0M8.6 16a5 5 0 0 1 6.8 0"/><circle cx="12" cy="19.5" r=".8"/></svg></span><div class="txt"><span class="row-title"><b>Network</b></span><small>Cards when your connection changes</small></div><input type="checkbox" class="sw" data-feature="netToasts"></label>
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><rect x="6" y="4" width="12" height="17" rx="2"/><path d="M9 4a3 3 0 0 1 6 0"/><path d="m9.5 14 2 2 3.5-4"/></svg></span><div class="txt"><span class="row-title"><b>Smart clipboard</b></span><small>Links, colors, math</small></div><input type="checkbox" class="sw" data-feature="smartClipboard"></label>
          </div>
        </div>
        <div class="group">
          <h2>Water</h2>
          <div class="card">
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M12 3s6 6.5 6 11a6 6 0 0 1-12 0c0-4.5 6-11 6-11Z"/></svg></span><div class="txt"><span class="row-title"><b>Water reminder</b></span><small>A reminder to drink water, now and then</small></div><input type="checkbox" class="sw" data-feature="water"></label>
            <div class="row sub" data-needs="water"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg></span><div class="txt"><span class="row-title"><b>Every</b></span><small>How often the reminder comes</small></div>
              <div class="stepper" data-num="waterEvery" data-steps="15,30,45,60,90,120,180,240" data-unit="min"><button data-dir="-1" aria-label="Less">−</button><output></output><button data-dir="1" aria-label="More">+</button></div>
            </div>
            <div class="row sub" data-needs="water"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M6 3h12l-1.5 18h-9Z"/><path d="M7 10h10"/></svg></span><div class="txt"><span class="row-title"><b>Daily goal</b></span><small>Glasses of water to aim for each day</small></div>
              <div class="stepper" data-num="waterGoal" data-steps="4,5,6,7,8,9,10,11,12,14,16" data-unit="glass"><button data-dir="-1" aria-label="Less">−</button><output></output><button data-dir="1" aria-label="More">+</button></div>
            </div>
          </div>
        </div>
      </section>

"##, ""),
    ("prefs/index.html", r##"        <div class="group">
          <h2>Privacy</h2>"##, r##"        <div class="group">
          <h2>Water</h2>
          <div class="card">
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M12 3s6 6.5 6 11a6 6 0 0 1-12 0c0-4.5 6-11 6-11Z"/></svg></span><div class="txt"><span class="row-title"><b>Water reminder</b></span><small>A reminder to drink water, now and then</small></div><input type="checkbox" class="sw" data-feature="water"></label>
            <div class="row sub" data-needs="water"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg></span><div class="txt"><span class="row-title"><b>Every</b></span><small>How often the reminder comes</small></div>
              <div class="stepper" data-num="waterEvery" data-steps="15,30,45,60,90,120,180,240" data-unit="min"><button data-dir="-1" aria-label="Less">−</button><output></output><button data-dir="1" aria-label="More">+</button></div>
            </div>
            <div class="row sub" data-needs="water"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M6 3h12l-1.5 18h-9Z"/><path d="M7 10h10"/></svg></span><div class="txt"><span class="row-title"><b>Daily goal</b></span><small>Glasses of water to aim for each day</small></div>
              <div class="stepper" data-num="waterGoal" data-steps="4,5,6,7,8,9,10,11,12,14,16" data-unit="glass"><button data-dir="-1" aria-label="Less">−</button><output></output><button data-dir="1" aria-label="More">+</button></div>
            </div>
          </div>
        </div>
        <div class="group">
          <h2>Privacy</h2>"##),
    // (1.8.7) In the browser: Address bar is off the list (its code stays for now); thin line or stay
    ("prefs/index.html", r##"                <button role="radio" data-browser="addr">Address bar</button>
"##, ""),
    // (1.8.7) internet use: live down / up and the ping (nova-services netspeed.rs, pages/views/netspeed.js)
    ("index.html", r##"<b id="net-val">…</b></div>
"##, r##"<b id="net-val">…</b></div>
                <div class="net-live"><span id="net-live"></span><span id="net-ping"></span></div>
"##),
    ("index.html", r##"        <div class="info-slide mt-slide" data-feat="meetings" hidden>
"##, r##"        <div class="info-slide net-slide" data-feat="slideNet">
          <div class="side"><svg class="s i-ico" viewBox="0 0 24 24"><path d="M12 4v15M6 13l6 6 6-6"/></svg><b id="i-rx" class="i-strong">0 KB/s</b></div>
          <div class="side"><svg class="s i-ico" viewBox="0 0 24 24"><path d="M12 20V5M6 11l6-6 6 6"/></svg><b id="i-tx" class="i-strong">0 KB/s</b><span id="i-ping" class="i-soft"></span></div>
        </div>
        <div class="info-slide mt-slide" data-feat="meetings" hidden>
"##),
    ("index.html", r##"  <script src="views/network.js"></script>
"##, r##"  <script src="views/network.js"></script>
  <script src="views/netspeed.js"></script>
"##),
    ("prefs/index.html", r##"            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2Z"/><path d="M4 19V5M9 7h6"/></svg></span><div class="txt"><span class="row-title"><b>Next Agpeya hour</b></span><small>The next Agpeya hour while it's closed</small></div><input type="checkbox" class="sw" data-feature="slidePrayer"></label>
"##, r##"            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2Z"/><path d="M4 19V5M9 7h6"/></svg></span><div class="txt"><span class="row-title"><b>Next Agpeya hour</b></span><small>The next Agpeya hour while it's closed</small></div><input type="checkbox" class="sw" data-feature="slidePrayer"></label>
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M22 12h-4l-3 9L9 3l-3 9H2"/></svg></span><div class="txt"><span class="row-title"><b>Internet speed</b></span><small>Download, upload and ping while it's closed</small></div><input type="checkbox" class="sw" data-feature="slideNet"></label>
"##),
    ("prefs/index.html", r##"            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><rect x="4" y="4" width="16" height="16" rx="3"/><path d="M12 16V8M8.5 11.5 12 8l3.5 3.5"/></svg></span><div class="txt"><span class="row-title"><b>Caps Lock</b></span><small>A card when Caps Lock turns on or off</small></div><input type="checkbox" class="sw" data-feature="capsToast"></label>
"##, r##"            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><rect x="4" y="4" width="16" height="16" rx="3"/><path d="M12 16V8M8.5 11.5 12 8l3.5 3.5"/></svg></span><div class="txt"><span class="row-title"><b>Caps Lock</b></span><small>A card when Caps Lock turns on or off</small></div><input type="checkbox" class="sw" data-feature="capsToast"></label>
            <label class="row"><span class="row-ico" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M5.5 12.5a10 10 0 0 1 4-2.7M8.6 16a5 5 0 0 1 6.8 0M2.5 9a15 15 0 0 1 5-3.2M21.5 9a15 15 0 0 0-8.4-4"/><circle cx="12" cy="19.5" r=".8"/><path d="m3 3 18 18"/></svg></span><div class="txt"><span class="row-title"><b>Slow internet</b></span><small>When the ping stays over 200 ms for a minute</small></div><input type="checkbox" class="sw" data-feature="slowNetToast"></label>
"##),
    // A Bible verse at the scheduled times (nova-app verse.rs, pages/views/verse.js): the
    // island's bridge and the script. The Settings toggle and time list are in
    // prefs/index.html itself (Bible section). The page's CSP needs no 'self' media
    // source: nothing plays local audio (the Psalms stream from st-takla.org, which
    // index.html already allows).
    ("preload.js", r##"  network: () => ipcRenderer.invoke('net-get'),
"##, r##"  network: () => ipcRenderer.invoke('net-get'),
  verse: () => ipcRenderer.invoke('verse-get'),
  verseChapter: (req) => ipcRenderer.invoke('verse-chapter', req),
  verseSource: (url) => ipcRenderer.send('verse-source', url),
  verseSchedule: () => ipcRenderer.invoke('verse-schedule-get'),
  onVerseSchedule: on('verse-schedule'),
"##),
    ("index.html", r##"  <script src="views/netspeed.js"></script>
"##, r##"  <script src="views/netspeed.js"></script>
  <script src="views/verse.js"></script>
"##),
    // Synced lyrics (nova-services lyrics.rs, pages/views/lyrics.js): the island's bridge and
    // the script. The الكلمات button and panel are built by the script itself.
    ("preload.js", r##"  network: () => ipcRenderer.invoke('net-get'),
"##, r##"  network: () => ipcRenderer.invoke('net-get'),
  lyrics: (req) => ipcRenderer.invoke('lyrics-get', req),
  lyricsSource: (url) => ipcRenderer.send('lyrics-source', url),
  lyricsUserSave: (req) => ipcRenderer.invoke('lyrics-user-save', req),
"##),
    ("index.html", r##"  <script src="views/verse.js"></script>
"##, r##"  <script src="views/verse.js"></script>
  <script src="views/lyrics.js"></script>
"##),
    // Phone Link (nova-app phonelink.rs, pages/views/phonelink.js): the island's
    // bridge and the script; the tab and view are built by the script itself.
    ("preload.js", r##"  network: () => ipcRenderer.invoke('net-get'),
"##, r##"  network: () => ipcRenderer.invoke('net-get'),
  phoneLinkGet: () => ipcRenderer.invoke('phonelink-get'),
  phoneLinkPairCode: () => ipcRenderer.invoke('phonelink-pair-code'),
  phoneLinkUnpair: (name) => ipcRenderer.invoke('phonelink-unpair', name),
  phoneLinkPhoneToggle: (name, on) => ipcRenderer.invoke('phonelink-phone-toggle', { name, on }),
  phoneLinkClear: () => ipcRenderer.invoke('phonelink-clear'),
  onPhoneLink: on('phonelink'),
  onPhoneLinkNotif: on('phonelink-notif'),
"##),
    ("index.html", r##"  <script src="views/lyrics.js"></script>
"##, r##"  <script src="views/lyrics.js"></script>
  <script src="views/phonelink.js"></script>
"##),
];

/// The file's bytes with this file's PATCHES made (each must match exactly once).
fn patched(rel: &str, bytes: Vec<u8>) -> Vec<u8> {
    let mine: Vec<_> = PATCHES.iter().filter(|(f, _, _)| *f == rel).collect();
    if mine.is_empty() {
        return bytes;
    }
    let mut text = String::from_utf8(bytes).unwrap().replace("\r\n", "\n");
    for (_, from, to) in mine {
        let n = text.matches(from).count();
        assert!(n == 1, "patch for {rel}: expected one match of {from:?}, found {n} (the 1.7 file changed)");
        text = text.replace(from, to);
    }
    text.into_bytes()
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, base, out);
        } else {
            out.push(p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"));
        }
    }
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "ttf" => "font/ttf",
        "png" => "image/png",
        "mp3" => "audio/mpeg",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir.join("../../..").canonicalize().unwrap();
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut files: Vec<String> = Vec::new();
    for (dir, exts) in SERVED {
        let folder = root.join(dir);
        let mut names: Vec<String> = fs::read_dir(&folder).unwrap().filter_map(|e| e.ok()).filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for name in names {
            let rel = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            let ext = name.rsplit('.').next().unwrap_or("");
            if exts.contains(&ext) && !SKIP.contains(&rel.as_str()) {
                files.push(rel);
            }
        }
    }
    files.extend(EXTRA.iter().map(|s| s.to_string()));
    // the top-level html/css/js are the island page only; drop anything else that is not a page file
    files.retain(|f| f.contains('/') || matches!(f.as_str(), "index.html" | "style.css" | "themes.css" | "renderer.js") || EXTRA.contains(&f.as_str()));

    // 1.8's own page files: added, or in place of the repo's
    let overlay = root.join(OVERLAY);
    let mut own: Vec<String> = Vec::new();
    if overlay.exists() {
        walk(&overlay, &overlay, &mut own);
        own.sort();
        println!("cargo:rerun-if-changed={}", overlay.to_string_lossy());
    }
    for rel in &own {
        if !OVERLAY_PRELOADS.contains(&rel.as_str()) && !files.contains(rel) {
            files.push(rel.clone());
        }
    }

    // where a file's bytes come from: the overlay, a patched copy, or the repo
    let abs = |rel: &str| -> String {
        let src = if own.iter().any(|o| o == rel) { overlay.join(rel) } else { root.join(rel) };
        println!("cargo:rerun-if-changed={}", src.to_string_lossy());
        if PATCHES.iter().any(|(f, _, _)| *f == rel) {
            let copy = out_dir.join("patched").join(rel);
            fs::create_dir_all(copy.parent().unwrap()).unwrap();
            fs::write(&copy, patched(rel, fs::read(&src).unwrap())).unwrap();
            return copy.to_string_lossy().replace('\\', "/");
        }
        src.to_string_lossy().replace('\\', "/")
    };

    let mut code = String::from("pub static FILES: &[(&str, &[u8], &str)] = &[\n");
    let mut manifest = String::new();
    for rel in &files {
        let path = abs(rel);
        let bytes = fs::read(Path::new(&path)).unwrap();
        writeln!(manifest, "{:x}  {rel}", Sha256::digest(&bytes)).unwrap();
        writeln!(code, "    ({rel:?}, include_bytes!({path:?}), {:?}),", mime(rel)).unwrap();
    }
    code.push_str("];\n");
    for (name, rel) in [("PRELOAD_NOVA", "preload.js"), ("PRELOAD_PREFS", "prefs/preload.js"), ("PRELOAD_MINI", "mini/preload.js"), ("PRELOAD_PSALMS", "psalms/preload.js"), ("PRELOAD_TASKS", "tasks/preload.js")] {
        let path = abs(rel);
        let bytes = fs::read(Path::new(&path)).unwrap();
        writeln!(manifest, "{:x}  {rel}", Sha256::digest(&bytes)).unwrap();
        writeln!(code, "pub static {name}: &str = include_str!({path:?});").unwrap();
    }
    writeln!(code, "pub static MANIFEST: &str = {manifest:?};").unwrap();
    fs::write(out_dir.join("assets.rs"), code).unwrap();
}
