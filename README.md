# cosmic-airpods

A lightweight background AirPods tray indicator for Linux desktops with system tray support.

> [!NOTE]
> **AI Disclaimer:** This project (code, packaging, and documentation) was created with the assistance of AI. It was tested on Fedora Linux (COSMIC) with AirPods Pro 2 and is provided **as-is** without warranty under the GPL-3.0-only license. Please review any system configuration changes before applying them.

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

## Build & Install (RPM)

### 1. Prerequisites

```bash
sudo dnf install rust cargo gcc
cargo install cargo-generate-rpm
```

### 2. Build & Install the RPM

```bash
cargo build --release
cargo generate-rpm
sudo dnf install ./target/generate-rpm/cosmic-airpods-*.rpm
```

Autostart is registered via `/etc/xdg/autostart/` and can be managed or disabled anytime in your desktop environment's Startup Applications settings.

### Uninstall

```bash
sudo dnf remove cosmic-airpods
```

---

## System Configuration (Manual)

The RPM package intentionally does not modify Bluetooth or WirePlumber configurations.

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

## Notes

- **Case battery:** AirPods only report the charging case level while at least one earbud is in the case or the lid is open.
- **Exclusive connection:** Do not run LibrePods and `cosmic-airpods` at the same time against the same AirPods.

---

## Attribution & License

Protocol details are based on the [LibrePods](https://github.com/librepods-org/librepods) project.

Licensed under **GPL-3.0-only**. See [LICENSE](LICENSE) for details.
