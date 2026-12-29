# cosmic-airpods

A lightweight **background daemon with a dynamic System Tray indicator** for **Apple AirPods Pro 2** on the **COSMIC™ desktop** (and any Wayland desktop supporting StatusNotifierItem), written in Rust with `libcosmic` and `ksni`.

When your AirPods are **disconnected**, the tray icon unregisters completely so the panel uses **0 pixels** — no hidden placeholder, no blocked spacing. When they connect, the tray icon displays the active battery percentage (with a colored battery bar), and clicking it opens a native COSMIC details window showing **Left**, **Right**, and **Case** levels, **Noise Control**, and **In-ear auto-pause**.

---

## Features

- **Zero-Pixel Disconnect:** Runs as a headless background daemon (`systemd --user` service). Registers its StatusNotifierItem tray icon only while AirPods are connected and unregisters it immediately on disconnect.
- **Crisp Battery Tray Icon:** Renders a 64×64 ARGB32 battery percentage with a high-contrast dark outline and bottom battery bar (green > 30%, amber 16–30%, red ≤ 15%, cyan when charging). No external font or image libraries required.
- **Left-Click Details Window (`libcosmic`):**
  - Separate battery bars and percentages for **Left**, **Right**, and **Case** (with `⚡` charging indicator).
  - Ear-detection status summary (*Both AirPods in ear*, *One AirPod in ear*, *Out of ear*).
  - **Noise Control** mode switcher (*Off*, *Transparency*, *Adaptive*, *ANC*).
  - Persistent **In-ear auto-pause** toggle stored via `cosmic-config`.
  - Closes cleanly on `Escape` or window close without stopping the background daemon.
- **Right-Click Tray Menu:** Quick battery summary, *Show Details*, Noise Control radio selector, *In-Ear Auto-Pause* checkmark, and *Quit*.
- **Smart Auto-Pause / Auto-Resume:**
  - Uses AACP ear-detection notifications over Bluetooth L2CAP (`PSM 0x1001`).
  - Pauses only currently playing MPRIS media players on bud removal, and resumes only those players on reinsertion.
  - Ignores the initial ear-detection snapshot right after connecting.
- **AVRCP Play/Pause via WirePlumber:** Includes a WirePlumber 0.5+ drop-in config enabling `bluez5.dummy-avrcp-player` so hardware stem/AVRCP play/pause events integrate cleanly.
- **Zero C Bluetooth Header Dependency:** Uses BlueZ over D-Bus (`zbus`) for discovery and a native Linux `AF_BLUETOOTH` `SOCK_SEQPACKET` L2CAP socket via `libc`.

---

## Prerequisites

### Fedora (COSMIC)

```bash
sudo dnf install rust cargo rustfmt clippy just gcc \
  wayland-devel libxkbcommon-devel dbus-devel \
  fontconfig-devel freetype-devel expat-devel
```

### Pop!_OS / Ubuntu / Debian

```bash
sudo apt install just gcc pkg-config \
  libwayland-dev libxkbcommon-dev libdbus-1-dev \
  libfontconfig-dev libfreetype-dev libexpat1-dev
# Rust toolchain via https://rustup.rs/
```

---

## System Setup

### 1. BlueZ Vendor ID (required for AirPods Pro 2 AACP)

Add or uncomment `DeviceID` under `[General]` in `/etc/bluetooth/main.conf`:

```ini
[General]
DeviceID = bluetooth:004C:0000:0000
```

Restart Bluetooth and **re-pair** your AirPods so BlueZ refreshes cached metadata:

```bash
sudo systemctl restart bluetooth
```

> **Note:** This is a pragmatic workaround required by Apple's AirPods firmware, which only exposes AACP (`PSM 0x1001`) to hosts advertising Apple's Vendor ID (`0x004C`).

### 2. WirePlumber AVRCP Dummy Player

Install the included WirePlumber 0.5+ user drop-in config and restart WirePlumber:

```bash
just install-wireplumber
```

This writes `~/.config/wireplumber/wireplumber.conf.d/51-bluez-avrcp.conf`:

```spa-json
monitor.bluez.properties = {
  bluez5.dummy-avrcp-player = true
}
```

---

## Build, Test & Install

```bash
# Format check, clippy (-D warnings), and unit tests
just check

# Build optimized release binary
just build-release

# Install binary, .desktop entry, icon, and systemd user unit
just install

# Enable and start the background service automatically at login
just enable-service
```

### Manage the Background Service

```bash
systemctl --user status cosmic-airpods.service
journalctl --user -u cosmic-airpods.service -f
just disable-service
```

### Debug Logging

```bash
just run
# or directly:
RUST_LOG=cosmic_airpods=debug cosmic-airpods
```

---

## Architecture

```text
src/
├── main.rs              # Tracing initialization & headless cosmic::app::run daemon
├── app.rs               # Event loop, tray/BT/MPRIS wiring, on-demand details window
├── config.rs            # Persistent cosmic-config settings
├── tray/
│   ├── mod.rs           # Dynamic ksni StatusNotifierItem lifecycle & right-click menu
│   └── icon.rs          # Pure 64x64 ARGB32 battery icon renderer + unit tests
├── protocol/
│   └── aacp.rs          # Pure, bounds-checked AACP encoder/decoder + unit tests
├── bluetooth/
│   └── mod.rs           # BlueZ D-Bus discovery + async L2CAP SEQPACKET transport
└── media/
    └── mod.rs           # Pure AutoPauseState machine + zbus MPRIS controller
resources/
├── icons/               # Application SVG icon
├── systemd/             # cosmic-airpods.service user unit
├── wireplumber/         # 51-bluez-avrcp.conf drop-in for WirePlumber 0.5+
└── *.desktop            # Standard application desktop entry
```

### Notes

- **Case battery visibility:** Due to Apple AirPods hardware behavior, the charging case battery level is only broadcast while at least one AirPod is inside the case or the lid is open. The daemon retains the last known case level until updated.
- **Exclusive L2CAP channel:** Only one process can hold the AirPods AACP L2CAP channel (`PSM 0x1001`) at a time. Do not run LibrePods and `cosmic-airpods` simultaneously against the same AirPods.

---

## Attribution & License

AACP packet formats, opcodes, and control command IDs are based on the reverse-engineering work of the [LibrePods](https://github.com/librepods-org/librepods) project.

This project is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See [LICENSE](LICENSE) for details.
