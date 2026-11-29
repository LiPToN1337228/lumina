# Lumina

**Native AirPlay Screen Mirroring for Windows** — mirror your iPhone from Control Center → Screen Mirroring, with a clean desktop receiver written in Rust.

![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)

## What it does

- Appears on your iPhone as **Lumina** (no app on the phone)
- Receives **AirPlay Screen Mirroring** over Wi‑Fi
- Hardware decode via Windows Media Foundation (H.264 / HEVC)
- Soft Fit / Fill / Stretch scaling (not locked like macOS mirroring)
- AAC‑ELD audio while mirroring
- Single portable `.exe`

Target frame rate is **60 fps** (the practical AirPlay ceiling from iPhone).

## Requirements

- Windows 10 / 11 (x64)
- PC and iPhone on the **same LAN** (prefer 5 GHz Wi‑Fi; Ethernet on the PC is ideal)
- For HEVC streams: Windows HEVC Video Extensions (usually already present)

## Use

1. Run `lumina.exe`
2. On iPhone: **Control Center → Screen Mirroring → Lumina**
3. If a PIN appears in Lumina, enter it on the phone

| Input | Action |
| --- | --- |
| `S` / Scale chip | Cycle Fit → Fill → Stretch |
| `F11` | Fullscreen (OS / window) |
| Close window | Quit |

## Build

```powershell
cargo build --release
```

Binary: `target\release\lumina.exe`

Rust **1.85+** (edition 2024).

## Architecture

| Layer | Choice |
| --- | --- |
| AirPlay protocol | [`rust-airplay`](https://github.com/rust-airplay/rust-airplay) |
| Video decode | [`openipc-video`](https://github.com/neelsani/openipc-rs) (Media Foundation + D3D11) |
| UI | [Slint](https://slint.dev) |
| Audio | [`fdk-aac-rs`](https://crates.io/crates/fdk-aac-rs) + [`cpal`](https://crates.io/crates/cpal) |

## Licence

GPL-3.0-or-later. Linked AirPlay protocol code includes GPL-licensed FairPlay/playfair heritage — see dependencies’ notices.

AirPlay, FairPlay and iPhone are trademarks of Apple Inc. Lumina is an independent project and is not affiliated with Apple.
