# cosmic-applet-airpods

A native **COSMIC™ desktop panel applet** for **Apple AirPods Pro 2**, written in Rust with `libcosmic`.

It displays your active battery percentage directly in the COSMIC panel, opens a native popup with individual **Left**, **Right**, and **Case** battery levels, lets you switch **Noise Control** modes, and supports **in-ear detection auto-pause/resume** via MPRIS.

---

## Features

- **Panel Battery Indicator:** Shows a monochrome symbolic AirPods icon alongside the lowest active earbud battery percentage (adapts to horizontal and vertical panels).
- **Native COSMIC Popup:**
  - Separate battery bars and percentages for **Left**, **Right**, and **Case** (with charging indicator `⚡`).
  - Ear-detection status summary (*Both AirPods in ear*, *One AirPod in ear*, *Out of ear*).
  - **Noise Control** mode switcher (*Off*, *Transparency*, *Adaptive*, *ANC*).
  - Persistent toggles for **In-ear auto-pause** and **Minimize when disconnected** (stored via `cosmic-config`).
- **Smart Auto-Pause / Auto-Resume:**
  - Uses AACP ear-detection notifications over Bluetooth L2CAP (`PSM 0x1001`).
  - Pauses only currently playing MPRIS media players when you take an AirPod out, and resumes only those players when you put it back in.
  - Ignores the initial ear-detection snapshot right after connecting.
- **AVRCP Play/Pause via WirePlumber:** Includes a clean drop-in WirePlumber 0.5+ config enabling `bluez5.dummy-avrcp-player` so hardware stem/AVRCP play/pause events integrate cleanly.
- **Zero C Bluetooth Header Dependency:** Uses BlueZ over D-Bus (`zbus`) for device discovery and a native Linux `AF_BLUETOOTH` `SOCK_SEQPACKET` L2CAP socket via `libc`.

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

Then restart Bluetooth and **re-pair** your AirPods so BlueZ refreshes cached device metadata:

```bash
sudo systemctl restart bluetooth
```

### 2. WirePlumber AVRCP Dummy Player (recommended for AVRCP play/pause)

Install the included WirePlumber 0.5+ drop-in config and restart WirePlumber:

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

# Install to ~/.local (bin, .desktop, metainfo, symbolic SVG icon)
just install
```

### Enable in COSMIC

1. Open **COSMIC Settings → Desktop → Panel** (or **Dock**) **→ Configure applets**.
2. Click **Add applet** and select **AirPods**.
3. Drag it into the desired section (e.g. right/end next to Bluetooth and Audio).

### Debug Logging

```bash
just run
# or directly:
RUST_LOG=cosmic_applet_airpods=debug cosmic-applet-airpods
```

---

## Architecture

```text
src/
├── main.rs              # Tracing initialization & cosmic::applet::run
├── app.rs               # libcosmic panel view, popup UI, config & event wiring
├── config.rs            # Persistent cosmic-config settings
├── protocol/
│   └── aacp.rs          # Pure, bounds-checked AACP encoder/decoder + unit tests
├── bluetooth/
│   └── mod.rs           # BlueZ D-Bus discovery + async L2CAP SEQPACKET transport
└── media/
    └── mod.rs           # Pure AutoPauseState machine + zbus MPRIS controller
resources/
├── icons/               # Monochrome symbolic SVG icon
├── wireplumber/         # 51-bluez-avrcp.conf drop-in for WirePlumber 0.5+
├── *.desktop            # X-CosmicApplet=true, NoDisplay=true
└── *.metainfo.xml       # AppStream metadata providing com.system76.CosmicApplet
```

### Notes

- **Case battery visibility:** Due to Apple AirPods hardware behavior, the charging case battery level is only broadcast while at least one AirPod is inside the case or the lid is open. The applet retains the last known case level until updated.
- **Exclusive L2CAP channel:** Only one process can hold the AirPods AACP L2CAP channel (`PSM 0x1001`) at a time. Do not run LibrePods and this applet simultaneously against the same AirPods.

---

## Attribution & License

AACP packet formats, opcodes, and control command IDs are based on the reverse-engineering work of the [LibrePods](https://github.com/librepods-org/librepods) project.

This project is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See [LICENSE](LICENSE) for details.
