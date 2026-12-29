<div align="center">

# Astro Island

**A living island for your Windows desktop.**

Your music, apps, files and alerts in one glass capsule at the top of your screen — with a little companion who keeps you company.

[**Microsoft Store**](https://apps.microsoft.com/detail/9PHV3N1V2H7M) · Source published for verification

[![Stars](https://img.shields.io/github/stars/MinaDollero/astro-island?style=for-the-badge&label=Stars&color=f472b6&labelColor=1c1a2e&logo=github&logoColor=white)](../../stargazers)
[![Support on Ko-fi](https://img.shields.io/badge/Support-Ko--fi-ff5e5b?style=for-the-badge&labelColor=1c1a2e&logo=kofi&logoColor=white)](https://ko-fi.com/binamer)
[![Join on Telegram](https://img.shields.io/badge/Join-Telegram-2aabee?style=for-the-badge&labelColor=1c1a2e&logo=telegram&logoColor=white)](https://t.me/nova4apps)

![Meet Astro Island](site/assets/astro-01-hero.webp)

</div>

## Features

### Say hi to Nova
A little companion who lives in your island. Nova keeps you company while you focus, welcomes you back, cheers your wins, and reminds you to drink water and rest your eyes.

### Keeps playing while you browse
Title, artwork and live waveforms of whatever is playing, plus a floating mini player in one click.

### Everything you have, one click away
Up to 36 pinned apps in the island, in pages, with the ones already open first. A click brings the window you already have to the front instead of opening a second copy.

![Apps](site/assets/astro-02-apps.webp)

### The Agpeya hours and the Psalms
A countdown to the next of the seven Agpeya hours, and a random Bible verse from the Psalms (quoted from st-takla.org) on the island at each hour. All 150 psalms in Arabic, streamed from st-takla.org.

![The Agpeya hours](site/assets/astro-04-agpeya.webp)

### Downloads, at a glance
Progress, speed and time left while you work, with ASTRO DM — pause, resume or open a file in one click.

![Downloads on the island](site/assets/astro-03-downloads.webp)

### Make it yours
13 free themes in Settings → Themes, from liquid glass to pure black, sakura pink and pixel green. None of them makes Nova heavier, and the solid ones are even lighter.

### Smart about what you do
Copy a link, a sum or a color and the island knows what to do with it. It also lets you know when an app turns on your mic or camera.

![The clipboard with a copied link and colour, beside CPU and memory](site/assets/astro-05-system.webp)

### Your island, your way
Turn on only what you need from one simple settings window. Vertical on the screen edge, hides in full screen, starts with Windows.

### Your phone, on your desk
Pair your phone once over your own Wi-Fi: its notifications and clipboard reach the PC, with nothing passing through a server.

![Phone link](site/assets/astro-06-phone.webp)

## Install

1. Get **Astro Island** from the [Microsoft Store](https://apps.microsoft.com/detail/9PHV3N1V2H7M).
2. Run it. With the direct download, Windows may show "Windows protected your PC" because the app is not code-signed yet — choose **More info → Run anyway**. The Store version doesn't show it.
3. The island appears at the top of your screen. Press **Ctrl + Alt + I** to open it.

Requires Windows 10 or 11 (64-bit).

## Build from source

Astro Island is written in Rust; the app is in [`nova-next/`](nova-next/). You need Windows 10/11 and
[Rust](https://rustup.rs) (MSVC toolchain):

```bash
cd nova-next
cargo build --release -p nova-app     # target/release/nova-island.exe
```

Everything else (how the pages and the app fit together, tests, the installers) is in
[nova-next/README.md](nova-next/README.md). Want to help? Read [CONTRIBUTING.md](CONTRIBUTING.md) first.

## Support Astro Island ☕

Astro Island is free, with no ads and no tracking, and it always will be. If it makes your day a little better, you can buy us a coffee:

- **Ko-fi** (cards, PayPal): [ko-fi.com/binamer](https://ko-fi.com/binamer)
- **InstaPay** (Egypt): [Send via InstaPay](https://ipn.eg/S/binamerbm/instapay/38txJO)

Stars ⭐ and sharing it with a friend help a lot too.

## License

Copyright © 2026 Mina Botros. All rights reserved.

This repository is published for verification only: it is here so that the app, its version and its
build can be checked. It is not an offer of the source under any open-source licence. See [LICENSE](LICENSE).

The Aref Ruqaa font in `nova-next/assets/fonts/` is under the SIL Open Font License — see [OFL.txt](nova-next/assets/fonts/OFL.txt). Psalm audio and the Bible verses shown at each Agpeya hour come from [st-takla.org](https://st-takla.org) (الأنبا تكلا هيمانوت) and are credited where they appear.

The name "Astro Island" and its logo belong to the author.
