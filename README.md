<div align="center">
  <img src="assets/rustybatt-256.png" width="96" height="96" alt="RustyBatt Icon" />
  <h1>RustyBatt</h1>
  <p><strong>Native wireless peripheral battery monitor for Windows 10/11 &amp; RustyFiles Dock.</strong><br/>
  100% pure Rust &bull; Real GPU HyperGlass &bull; Zero telemetry &bull; Offline USB/HID database &bull; ~3 MB binary</p>

  <p>
    <a href="https://github.com/ixyren/rustybatt/releases/latest"><img src="https://img.shields.io/github/v/release/ixyren/rustybatt?style=flat-square&color=6FCF97&label=release" alt="Latest Release" /></a>
    <a href="https://github.com/ixyren/rustybatt/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/ixyren/rustybatt/release.yml?style=flat-square&label=CI" alt="CI Status" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/ixyren/rustybatt?style=flat-square&color=6FCF97" alt="MIT License" /></a>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-1A201C?style=flat-square" alt="Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/rust-100%25%20native-6FCF97?style=flat-square" alt="100% Pure Rust" />
  </p>

  <p>
    <strong>English</strong> &middot; <a href="README.es.md">Español</a>
  </p>
</div>

---

<p align="center">
  <img src="docs/screenshots/flyout_hyperglass.png" width="440" alt="RustyBatt GPU HyperGlass Flyout" />
</p>
<p align="center">
  <img src="docs/screenshots/dock_styles.png" width="520" alt="RustyBatt Dock Tray Styles" />
</p>

## Highlights

- **Native RustyFiles Dock Integration** — Automatically anchors inside `rustyfiles.DockGap` (`RightTray`, `LeftCenter`, or `RightCenter`) and adapts to thin docks. On full-width `DockBackdropGlass` bars it blends straight onto RustyFiles's own glass surface with zero double-border clutter; outside RustyFiles it falls back cleanly to the Windows system tray.
- **Real GPU HyperGlass (Direct3D 11 + DirectComposition)** — Live desktop backdrop capture via DXGI Desktop Duplication, 13-tap Jimenez mip-pyramid Gaussian frost, dual-normal SDF, Snell's law (`IOR = 1.5`) squircle edge refraction, Catmull-Rom + 16× anisotropic sampling, directional rim catchlight, and soft outer drop shadow — **with 5 real-time sliders** (`Frost`, `Refraction`, `Tint`, `Saturation`, `Surface`) right inside Settings, plus one-click sync from RustyFiles.
- **Live `look.json` Support** — In **`Auto`** mode, RustyBatt follows RustyFiles's live `look.json` (`RUSTYFILES_LOOK` → `<exe>/../../look.json` → `%LOCALAPPDATA%\rustyfiles-addons\look.json`), syncing theme (`light`, `dark`, `black`), colors, `hover`/`pressed`/`selection` tokens, `accent`, `text_percent`, `material`, and embedded `glass` parameters.
- **4 Redesigned Dock Indicator Styles** — **Cápsula**, **Anillos**, **Píldoras**, and **Compacto**, optically centered with `Segoe UI Variable Text`, `1.68×` Lucide/Fluent strokes, a white connected indicator for peripherals that do not report battery, and dimmed entries for previously seen disconnected devices.
- **Dynamic Minimalist Flyout & Smooth VSync Motion** — Bottom-anchored height smoothly adapts to 1–6 devices without scroll (7+ with a 4 px scrollbar) and expands cleanly for Settings. Clicking a device opens an elastic accordion with estimated remaining time, discharge sparkline, **inline Rename**, **Show/Hide in dock**, and **Delete** for disconnected devices.
- **Custom Rust Toast Notifications + RustyFiles Bridge** — Minimalist capsule toasts with 4 screen corners, 4 spring animations, a **single shared hover-freeze clock** (pauses indefinitely while hovered), and **3 custom-synthesized 48 kHz WAV sound packs** (*Sage Organic*, *Cyber Neon*, *Retro 16-Bit*, or *Mute*). Also sends silent WinRT notifications (`SetSuppressPopup(true)`) so RustyFiles logs them in its Notification Center without duplicating Windows popups.
- **Universal Offline Device Discovery (No Bloatware)** — Uses an embedded **`usb-ids v1.2026.6`** PHF lookup table plus direct HID/SetupAPI/BLE/XInput telemetry without needing Armoury Crate, G HUB, Synapse, or iCUE.
- **100% Pure Rust, Lightweight & Private** — Zero Electron, zero WebView2, zero background telemetry, zero self-updater, and zero network requests.

## Supported Devices & Protocols

| Brand / Protocol | Transport | Details |
| :--- | :--- | :--- |
| **GameSir** (e.g. G7 Pro) | 2.4 GHz / BT / USB | `0xFFF0` HID battery/charge query + XInput / RawGameController (never fakes `100% Charging` on `BATTERY_TYPE_WIRED` dongles) |
| **Logitech** | Lightspeed / Unifying / BT | HID++ 2.0 (`0x0005` real device name, `0x1004` UnifiedBattery, `0x1000` BatteryStatus, `0x1001` voltage curve) |
| **Razer** | 2.4 GHz / BT | 90-byte feature report (`0x07:0x80` battery + `0x07:0x84` charging status, OpenRazer CRC) |
| **Sony PlayStation** | USB / Bluetooth | DualSense, DualSense Edge, and DualShock 4 |
| **CompX / Nordic** (e.g. VXE, VGN, ATK) | 2.4 GHz / USB | Distinguishes live wired vs wireless and suppresses idle duplicate dongles |
| **SONiX** (`0x0C45`) | 2.4 GHz | Multi-probe HID query with clean *"Sin reporte"* indicator when stock firmware returns no battery byte |
| **ASUS ROG** | 2.4 GHz | Wireless battery query (`0x12 0x07`) |
| **SteelSeries / Corsair / HyperX** | 2.4 GHz | Direct headset battery reports |
| **Bluetooth / BLE** | Bluetooth Classic & LE | `BTHENUM` / `BTHLE` / `BTHHFENUM` with `DEVPKEY_Device_IsConnected` and PnP `ContainerId` battery lookup |
| **Generic HID Power** | USB / 2.4 GHz / BT | Standard `HidP_Feature` battery queries + offline `usb-ids v1.2026.6` naming |

## Installation

### Option 1: RustyFiles Add-on Store
Install **RustyBatt** directly from **Settings › Add-ons** in RustyFiles (managed updates and clean `--uninstall` removal).

### Option 2: Standalone Installer
Download **`RustyBatt-Setup-1.0.0-x64.exe`** from [Releases](https://github.com/ixyren/rustybatt/releases/latest) — a pure-Rust GUI installer (no UAC required) that installs to `%LOCALAPPDATA%\RustyBatt`, registers its AUMID for RustyFiles notifications, and optionally enables sign-in startup or replaces an older BatTray instance.

### Option 3: Build from Source
Requires Rust stable (`x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnullvm`):

```powershell
cargo test -p rb-core -p rb-icons -p rb-audio -p rb-telemetry -p rb-dock
cargo build --release --locked -p rb-app
cargo build --release --locked -p rb-setup
```

> Build `rb-app` before `rb-setup`, as the installer embeds `target/release/RustyBatt.exe`.

## Usage & CLI Flags

- **Left-click** the Dock indicator to toggle the device flyout.
- **Right-click** the Dock indicator (or click the gear icon) to open **Settings**.
- **Hover** a toast notification to freeze its dismiss timer indefinitely.
- **Supported CLI flags:**
  - `--theme <light|dark|black>` — Fallback theme hint from RustyFiles when `look.json` is not yet available.
  - `--lang <code>` — Accepted and safely ignored (UI is currently Spanish).
  - `--diag` — Runs a fast diagnostic poll and writes `%LOCALAPPDATA%\RustyBatt\diag.txt`.
  - `--uninstall` — Gracefully stops any running instance (`WM_QUIT_CLEAN`), removes `HKCU\...\Run\RustyBatt`, `HKCU\...\Uninstall\RustyBatt`, and `HKCU\...\AppUserModelId\RustyBatt.WirelessBattery`. When installed standalone, also removes the Start Menu shortcut and `%LOCALAPPDATA%\RustyBatt`. Unknown arguments are safely ignored.

## Privacy, Network & Storage

- **Network use:** **None.** RustyBatt makes zero network requests, contains no telemetry or analytics, and has no self-updater (updates are handled by RustyFiles Add-ons or manual download).
- **Stored data (retained on removal unless deleted manually):**
  - `%APPDATA%\RustyBatt\config.toml` — Theme, Dock style, HyperGlass sliders, notification settings, aliases, and hidden/dismissed device IDs.
  - `%LOCALAPPDATA%\RustyBatt\history.json` — Recent battery samples for discharge sparklines and time estimates.
- **External registry touches:**
  - `HKCU\Software\Classes\AppUserModelId\RustyBatt.WirelessBattery` — Registered so RustyFiles recognizes silent WinRT battery notifications.
  - `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\RustyBatt` — **Opt-in only** (only written if the user enables *Autoarranque* in Settings or checks it in `RustyBatt-Setup.exe`). Both keys are cleanly removed by `--uninstall`.
- **Binaries:** Currently **unsigned** (Windows SmartScreen may prompt *More info → Run anyway* on first standalone launch). Releases are built publicly on GitHub Actions from `vX.Y.Z` tags.

## Architecture

| Crate | Purpose |
| :--- | :--- |
| `rb-core` | Device models, `config.toml`, `history.json`, embedded `usb-ids v1.2026.6`, live `look.json` & `HyperGlassParams` |
| `rb-icons` | `tiny-skia` + `ab_glyph` (`Segoe UI Variable Text`), glyph alpha cache, vector icons, 4 Dock styles, `.ico` generator |
| `rb-audio` | Procedural 48 kHz stereo WAV synthesizer (*Sage Organic*, *Cyber Neon*, *Retro 16-Bit*) |
| `rb-telemetry` | Async multi-brand HID/BLE/XInput polling + `WM_INPUT`/`WM_DEVICECHANGE` wake monitor |
| `rb-dock` | Direct3D 11 + DirectComposition GPU HyperGlass engine (`hyperglass.hlsl`), RustyFiles Dock sync, Z-order guard, tray fallback |
| `rb-app` | Main app, VSync `DwmFlush` animation loop, dynamic Flyout, HyperGlass sliders, custom Toast + WinRT bridge |
| `rb-setup` | Pure-Rust GUI installer embedding `RustyBatt.exe` |

## Credits & License

- Optical HyperGlass model inspired by [tomacco/amazing-glass](https://github.com/tomacco/amazing-glass) (MIT) and Jimenez 13-tap mip downsampling.
- USB ID database powered by [`usb-ids`](https://crates.io/crates/usb-ids) (`linux-usb.org/usb.ids`).
- Licensed under the **[MIT License](LICENSE)** — © 2026 iXyren.
