# cosmic-airpods

A lightweight background AirPods tray indicator for the **COSMIC™ desktop** and other Linux desktops with system tray support.

> [!NOTE]
> **AI Disclaimer:** This project (code, install script, and documentation) was created with the assistance of AI. It was tested on Fedora Linux (COSMIC) with AirPods Pro 2 and is provided **as-is** without warranty under the GPL-3.0-only license. Please review any system configuration changes before applying them.

---

## Features

- Battery percentage directly in the system tray while connected
- Disappears completely when disconnected (zero panel space)
- Compact menu on left- or right-click with Left, Right, and Case battery levels (including charging status)
- Noise Control switching (Off, Transparency, Adaptive, ANC)
- In-Ear Detection with automatic pause and resume
- COSMIC-style monochrome icon that adapts to Dark and Light themes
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

## Installation

### 1. Prerequisites

- **Fedora:**
  ```bash
  sudo dnf install rust cargo gcc
  ```
- **Pop!_OS / Ubuntu / Debian:**
  ```bash
  sudo apt install gcc
  # Install Rust via https://rustup.rs/
  ```

### 2. Bluetooth Setup

Add or uncomment the following line under `[General]` in `/etc/bluetooth/main.conf`:

```ini
[General]
DeviceID = bluetooth:004C:0000:0000
```

Then restart Bluetooth and **re-pair** your AirPods:

```bash
sudo systemctl restart bluetooth
```

### 3. Install

```bash
./install.sh
```

The script builds and installs the app, adds it to your desktop autostart (`~/.config/autostart/`), and starts it in the background. You can manage or disable autostart anytime under **COSMIC Settings → Applications → Startup Applications**.

The script does not run `sudo` or modify `/etc/bluetooth/main.conf`.

Useful options:

```bash
./install.sh --skip-wireplumber   # Skip optional WirePlumber AVRCP setup
./install.sh --no-autostart       # Install without adding autostart or launching now
./install.sh --uninstall          # Remove the app and autostart entry
```

---

## Notes

- **Case battery:** AirPods only report the charging case level while at least one earbud is in the case or the lid is open.
- **Exclusive connection:** Do not run LibrePods and `cosmic-airpods` at the same time against the same AirPods.

---

## Attribution & License

Protocol details are based on the [LibrePods](https://github.com/librepods-org/librepods) project.

Licensed under **GPL-3.0-only**. See [LICENSE](LICENSE) for details.
