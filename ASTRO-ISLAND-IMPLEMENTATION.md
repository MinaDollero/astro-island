# Astro Island — implementation notes

This fork introduces the first safe branding layer for Astro Island.

## Product direction
- Brand: Astro Island
- Visual language: Cosmic Glass (midnight navy, cosmic violet, electric blue)
- Product layout: Hybrid — floating Island plus a separate Control Center window
- Tagline: Your desktop. Your universe.

## What changed in this first pass
- Added `nova-next/pages/astro-brand.css`, an overlay stylesheet for the Island and Settings window.
- Updated `nova-next/crates/nova-assets/build.rs` overlay patches so the embedded Island page loads the new stylesheet and shows the Astro Island title.
- Updated the embedded Settings title and header label to Astro Island Control Center / Astro Island.
- Kept upstream Rust crate names, IPC channels, data folders, and installer identity unchanged for compatibility in this first pass.

## Build (Windows 10/11 x64)
Requirements: Rust MSVC toolchain and WebView2 Runtime.

```powershell
cd nova-next
cargo check --workspace
cargo test --workspace
cargo build --release -p nova-app
```

The binary is still named `nova-island.exe` in this first pass. Renaming the executable and installer safely is a separate packaging migration; do not rename internal crate IDs or persisted data directories blindly.

## Next implementation steps
1. Run the Windows build and visual regression tests.
2. Add a dedicated Astro Control Center dashboard route/window, reusing the existing Settings window lifecycle and IPC contract.
3. Add the first new feature as an isolated service + IPC contract + UI module (recommended: Quick Notes).
4. Migrate installer display name, executable filename, app identity, shortcuts, and update metadata together.

## Astro Control Center visual pass
- Added `nova-next/pages/prefs/astro-brand.css`, loaded by the existing preference-page overlay link.
- Reworked the settings navigation into a horizontally scrolling top rail, with glass cards, cosmic gradients, violet/blue active states, and a matching titlebar.
- Renamed the visible Connections navigation label to Link and Support to About without changing page IDs or handlers.
- Kept all existing settings controls and their `data-feature` / `data-general` bindings intact.
- The source currently exposes tabs within the Island settings page; it does not have a separate Tabs page. Some Gaming / Link capabilities shown in the supplied references are Pro or not implemented in this source, so they are not represented as working controls unless a backend exists.


## v3 fixes (2026-12-23)

- Settings/Control Center window default size increased to 1120x760 DIPs (minimum 820x600) so the horizontal navigation and settings content have room.
- The page content now owns the remaining viewport height and scrolls vertically; the navigation scrolls independently horizontally.
- The floating Island window is hidden while the Settings/Control Center window is open and restored using the user's normal visibility/full-screen preferences when Settings closes.
- The Connections page heading is relabeled Link.

### Feature parity status
The supplied upstream source already contains working settings and services for many of the reference areas (General, Island tabs, themes, prayer/reminders, alerts/privacy, calendar iCal, downloads, plugin discovery, and troubleshooting). The screenshots also show features that are not implemented in this source tree, including the full Gaming mode/telemetry panel and cross-device phone Link synchronization. These require new Windows services and UI-to-Rust IPC work; they are not represented as working switches in this v3 patch.
