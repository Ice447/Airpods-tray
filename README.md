# cosmic-airpods

A lightweight, pure-Tokio **background daemon with a menu-only System Tray indicator** for **Apple AirPods Pro 2** on the **COSMIC™ desktop** (and any Wayland desktop supporting StatusNotifierItem), written in Rust with `ksni` and `zbus`.

When your AirPods are **disconnected**, the tray icon unregisters completely so the panel uses **0 pixels** — no hidden placeholder, no blocked spacing. When they connect, the tray icon displays the active battery percentage (with a colored battery bar), and **left-click or right-click** opens a compact, panel-anchored menu directly in the Status Area with **Left**, **Right**, and **Case** battery levels, **Noise Control**, and **In-ear auto-pause**.

---

## Features

- **Zero-Pixel Disconnect:** Runs as a headless `systemd --user` service. Registers its StatusNotifierItem tray icon only while AirPods are connected and unregisters it immediately on disconnect.
- **COSMIC-Style Symbolic Tray Icon:** Generates a crisp monochrome `24x24` vector SVG (rounded geometric digits, subtle rounded pill bar, and minimal charging bolt) written atomically to `$XDG_RUNTIME_DIR/cosmic-airpods/icons/`. COSMIC's Status Area tints it automatically to match your Dark/Light theme.
- **Single-Instance Guard:** Uses an exclusive non-blocking `flock` in `$XDG_RUNTIME_DIR/cosmic-airpods.lock` so duplicate instances cannot race for Bluetooth L2CAP `PSM 0x1001`.
- **Compact Panel-Anchored Menu (`MENU_ON_ACTIVATE = true` / `ItemIsMenu = true`):**
  - Opens directly on **left-click** (and right-click) — no tiled/fullscreen window.
  - Device name + ear-detection status (*Both in ear*, *One in ear*, *Out of ear*).
  - Separate **Left**, **Right**, and **Case** battery rows (with `⚡` charging indicator).
  - **Noise Control** radio switcher (*Off*, *Transparency*, *Adaptive*, *ANC*).
  - Persistent **In-Ear Auto-Pause** toggle stored in `$XDG_CONFIG_HOME/cosmic-airpods/config`.
  - Clean *Quit* action.
- **Smart Auto-Pause / Auto-Resume:**
  - Uses AACP ear-detection notifications over Bluetooth L2CAP (`PSM 0x1001`).
  - Pauses only currently playing MPRIS media players on bud removal, and resumes only those players on reinsertion.
  - Ignores the initial ear-detection snapshot right after connecting.
- **AVRCP Play/Pause via WirePlumber:** Includes a WirePlumber 0.5+ drop-in config enabling `bluez5.dummy-avrcp-player` so hardware stem/AVRCP play/pause events integrate cleanly.
- **Tiny Footprint & Zero GUI Toolkit Dependencies:** Pure Tokio + `ksni` + `zbus` + `libc` (no `libcosmic`, no Wayland/font/image dev headers, no C BlueZ headers).

---

## Compatibility

> **Note:** Only **AirPods Pro 2** has been tested directly. Other models rely on the shared Apple AACP protocol (based on LibrePods) and are currently **untested**.

| Model | Status | Battery | In-Ear Auto-Pause | Noise Control |
| :--- | :--- | :--- | :--- | :--- |
| **AirPods Pro 2 (Lightning / USB-C)** | **Tested** | L / R / Case | Yes | Off, Transp., Adaptive, ANC |
| **AirPods Pro 1** | Untested (expected) | L / R / Case | Expected | Off, Transp., ANC *(no Adaptive)* |
| **AirPods 4 (ANC)** | Untested (expected) | L / R / Case | Expected | Off, Transp., Adaptive, ANC |
| **AirPods 4 / 3** | Untested (expected) | L / R / Case | Expected | N/A *(no ANC hardware)* |
| **AirPods 2** | Untested (partial) | L / R / Case *(basic)* | Limited | N/A *(no ANC hardware)* |
| **AirPods Max** | Untested (expected) | Single battery | Expected *(head detection)* | Off, Transp., ANC *(no Adaptive)* |
| **AirPods 1** | Untested (limited) | Limited / older firmware | Limited | N/A |

Non-ANC models automatically omit the Noise Control menu section when no listening mode is reported, and single-battery headsets (such as AirPods Max) display a single `Battery` row.

---

## Prerequisites

### Fedora (COSMIC)

```bash
sudo dnf install rust cargo rustfmt clippy just gcc
```

### Pop!_OS / Ubuntu / Debian

```bash
sudo apt install just gcc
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

## Quick Install

Use the included install script (does **not** run `sudo` or edit `/etc/bluetooth/main.conf` automatically):

```bash
./install.sh
```

Useful flags:

```bash
./install.sh --skip-wireplumber   # Do not install/restart 51-bluez-avrcp.conf
./install.sh --no-service         # Install files without enabling/starting systemd service
./install.sh --uninstall          # Stop/disable service and remove installed files
```

Alternatively, you can use `just`:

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
├── main.rs              # Pure Tokio daemon loop, signal handling & worker wiring
├── config.rs            # Minimal XDG key-value config ($XDG_CONFIG_HOME/cosmic-airpods/config)
├── tray/
│   ├── mod.rs           # Menu-only ksni StatusNotifierItem (ItemIsMenu = true)
│   └── icon.rs          # COSMIC-style symbolic SVG generator & runtime IconCache + unit tests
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

## AI Disclaimer

This project — including the Rust source code, install script, systemd unit, and documentation — was created with the assistance of AI. It was built, linted, unit-tested, and verified locally on **Fedora Linux 45 (COSMIC)** with **Apple AirPods Pro 2**.

Please review the code and any configuration changes (especially the optional WirePlumber drop-in and the manual BlueZ `/etc/bluetooth/main.conf` adjustment) before running them on your own system. The software is provided **"as is"** without warranty of any kind under the terms of the GPL-3.0-only license.

---

## Attribution & License

AACP packet formats, opcodes, and control command IDs are based on the reverse-engineering work of the [LibrePods](https://github.com/librepods-org/librepods) project.

This project is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See [LICENSE](LICENSE) for details.
