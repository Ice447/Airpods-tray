# Airpods-Applet

[![Release](https://img.shields.io/github/v/release/Ice447/Airpods-Applet?include_prereleases&label=Release&color=007ec6)](https://github.com/Ice447/Airpods-Applet/releases)
![Linux](https://img.shields.io/badge/Linux-Desktop-3ddc84?logo=linux&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-2024-ce422b?logo=rust&logoColor=white)
[![License](https://img.shields.io/badge/License-GPL--3.0%2B-7f52ff)](LICENSE)

A lightweight background AirPods tray indicator for Linux desktops with system tray support.

> [!NOTE]
> **AI Disclaimer:** This project (code, packaging, and documentation) was created with the assistance of AI. It was tested on Fedora Linux (COSMIC) with AirPods Pro 2 and is provided **as-is** without warranty under the GPL-3.0-or-later license. Please review any system configuration changes before applying them.

---

## Features

- Battery percentage directly in the system tray while connected
- Disappears completely when disconnected (zero panel space)
- Compact menu on left- or right-click with Left, Right, and Case battery levels (including charging status)
- Noise Control switching (Off, Transparency, Adaptive, ANC)
- In-Ear Detection with automatic pause and resume
- Minimal monochrome tray icon that adapts to Dark and Light themes
- Lightweight background service with automatic startup

---

## Compatibility

Only **AirPods Pro 2** has been tested directly. Other models are currently **untested**.

| Model | Status | Battery | In-Ear Auto-Pause | Noise Control |
| :--- | :--- | :--- | :--- | :--- |
| **AirPods Pro 2 (Lightning / USB-C)** | **Tested** | L / R / Case | Yes | Off, Transp., Adaptive, ANC |
| **AirPods Pro 1** | Untested (expected) | L / R / Case | Expected | Off, Transp., ANC *(no Adaptive)* |
| **AirPods 4 (ANC)** | Untested (expected) | L / R / Case | Expected | Off, Transp., Adaptive, ANC |
| **AirPods 4 / 3** | Untested (expected) | L / R / Case | Expected | N/A *(no ANC hardware)* |
| **AirPods 2** | Untested (partial) | L / R / Case *(basic)* | Limited | N/A *(no ANC hardware)* |
| **AirPods Max** | Untested (expected) | Single battery | Expected *(head detection)* | Off, Transp., ANC *(no Adaptive)* |
| **AirPods 1** | Untested (limited) | Limited / older firmware | Limited | N/A |

---

## System Configuration (Manual)

Packages intentionally do not modify Bluetooth or WirePlumber configurations. Complete these steps before or after installing.

### 1. Bluetooth Vendor ID (required)

Add or uncomment the following line under `[General]` in `/etc/bluetooth/main.conf`:

```ini
[General]
DeviceID = bluetooth:004C:0000:0000
```

Then restart Bluetooth and **re-pair** your AirPods:

```bash
sudo systemctl restart bluetooth
```

### 2. WirePlumber AVRCP Play/Pause (optional)

Create `~/.config/wireplumber/wireplumber.conf.d/51-bluez-avrcp.conf`:

```spa-json
monitor.bluez.properties = {
  bluez5.dummy-avrcp-player = true
}
```

Then restart WirePlumber:

```bash
systemctl --user restart wireplumber
```

---

## Installation

RPM and DEB packages register autostart via `/etc/xdg/autostart/` (manageable in your desktop environment's Startup Applications settings) and do not touch Bluetooth or WirePlumber configs.

### Fedora (RPM)

```bash
sudo dnf install rust cargo gcc
cargo install cargo-generate-rpm

cargo build --release
cargo generate-rpm
sudo dnf install ./target/generate-rpm/cosmic-airpods-*.rpm
```

Uninstall:

```bash
sudo dnf remove cosmic-airpods
```

### Debian / Ubuntu / Pop!_OS (DEB)

```bash
sudo apt install git gcc curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

cargo install cargo-deb
cargo deb
sudo apt install ./target/debian/cosmic-airpods_*.deb
```

Uninstall:

```bash
sudo apt remove cosmic-airpods
```

### Manual (Other Distros / From Source)

Requires `gcc` and a recent Rust toolchain (edition 2024, recommended via [rustup.rs](https://rustup.rs/)).

```bash
cargo build --release

install -Dm0755 target/release/cosmic-airpods ~/.local/bin/cosmic-airpods
install -Dm0644 resources/icons/io.github.ice.CosmicAirpods.svg ~/.local/share/icons/hicolor/scalable/apps/io.github.ice.CosmicAirpods.svg

mkdir -p ~/.local/share/applications ~/.config/autostart
sed "s|^Exec=.*|Exec=$HOME/.local/bin/cosmic-airpods|" resources/io.github.ice.CosmicAirpods.desktop \
  > ~/.local/share/applications/io.github.ice.CosmicAirpods.desktop
sed "s|^Exec=.*|Exec=$HOME/.local/bin/cosmic-airpods|" resources/io.github.ice.CosmicAirpods.autostart.desktop \
  > ~/.config/autostart/io.github.ice.CosmicAirpods.desktop
```

Uninstall:

```bash
pkill -x cosmic-airpods || true
rm -f ~/.local/bin/cosmic-airpods \
      ~/.local/share/applications/io.github.ice.CosmicAirpods.desktop \
      ~/.local/share/icons/hicolor/scalable/apps/io.github.ice.CosmicAirpods.svg \
      ~/.config/autostart/io.github.ice.CosmicAirpods.desktop
```

---

## Notes

- **Case battery:** AirPods only report the charging case level while at least one earbud is in the case or the lid is open.
- **Exclusive connection:** Do not run LibrePods and `cosmic-airpods` at the same time against the same AirPods.

---

## Attribution & License

Protocol details are based on the [LibrePods](https://github.com/librepods-org/librepods) project.

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE) for details.
