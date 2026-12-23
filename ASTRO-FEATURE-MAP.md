# Astro Island — reference feature map

The supplied nine screenshots are the visual/functional reference for the Control Center.

## Available in the current source (preserved)
- General: language, color/accent, startup, shortcut, update behavior, location and system preferences.
- Island: placement/orientation and feature visibility; the tab visibility choices are inside this page.
- Themes: built-in theme gallery.
- Alerts & Privacy: volume/brightness/battery/keyboard/caps-lock/screenshot and privacy controls.
- Link/Connections: calendar iCal integration, browser downloads, download folders, troubleshooting and reset.
- Plugins: plugin discovery/install management.
- About/Support: support links and app information.
- Existing companion moments, water reminders, Agpeya/Bible and task features remain in their existing pages.

## Not implemented as working features in this source
- The Gaming page shown in the reference (game detection, quiet play, strip sizing, CPU temperature overlay, FPS/GPU metrics and per-game profiles) has no corresponding settings/backend in this source. We have not added fake switches for it.
- The phone-to-PC Nova Link shown in the reference is marked as coming soon in the reference itself; the current source has calendar and downloads connections, not phone pairing or cross-device clipboard/file sync.
- The screenshot's separate Tabs page is represented by the tab-visibility controls within the existing Island page. Moving those controls into a separate page requires a deliberate HTML/JS refactor and regression tests.

## Build validation
The archive contains source changes only. Build and runtime validation must be completed on Windows with the MSVC linker and WebView2 Runtime installed.
