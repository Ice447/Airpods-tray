#!/usr/bin/env bash
set -euo pipefail

APP_NAME="cosmic-airpods"
APP_ID="io.github.ice.CosmicAirpods"
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

PREFIX="${PREFIX:-${HOME}/.local}"
BIN_DIR="${PREFIX}/bin"
APPS_DIR="${PREFIX}/share/applications"
ICON_DIR="${PREFIX}/share/icons/hicolor/scalable/apps"
SYSTEMD_USER_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/systemd/user"
WIREPLUMBER_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/wireplumber/wireplumber.conf.d"

BIN_DST="${BIN_DIR}/${APP_NAME}"
DESKTOP_DST="${APPS_DIR}/${APP_ID}.desktop"
ICON_DST="${ICON_DIR}/${APP_ID}.svg"
SERVICE_DST="${SYSTEMD_USER_DIR}/${APP_NAME}.service"
WIREPLUMBER_DST="${WIREPLUMBER_DIR}/51-bluez-avrcp.conf"

MODE="install"
INSTALL_WIREPLUMBER=1
ENABLE_SERVICE=1

usage() {
    cat <<EOF
Usage: ./install.sh [OPTIONS]

Build and install ${APP_NAME} into \${PREFIX:-~/.local} as a systemd user service.

Options:
  --skip-wireplumber  Do not install or restart the WirePlumber AVRCP config
  --no-service        Install files without enabling/starting the user service
  --uninstall         Stop/disable the service and remove installed files
  -h, --help          Show this help message
EOF
}

for arg in "$@"; do
    case "${arg}" in
        --uninstall)
            MODE="uninstall"
            ;;
        --skip-wireplumber)
            INSTALL_WIREPLUMBER=0
            ;;
        --no-service)
            ENABLE_SERVICE=0
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Error: unknown option '${arg}'" >&2
            usage >&2
            exit 1
            ;;
    esac
done

update_desktop_caches() {
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "${PREFIX}/share/icons/hicolor" >/dev/null 2>&1 || true
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "${APPS_DIR}" >/dev/null 2>&1 || true
    fi
}

check_bluez_config() {
    local main_conf="/etc/bluetooth/main.conf"
    if [[ -r "${main_conf}" ]] && grep -Eq '^[[:space:]]*DeviceID[[:space:]]*=[[:space:]]*bluetooth:004C:' "${main_conf}"; then
        echo "OK: BlueZ DeviceID for Apple (004C) found in ${main_conf}."
    else
        cat <<EOF

[Action required] BlueZ Vendor ID not detected in ${main_conf}
AirPods Pro 2 only expose battery/ear-detection/ANC over AACP (L2CAP PSM 0x1001)
when BlueZ advertises Apple's Vendor ID. Add this manually under [General] in
${main_conf}:

  DeviceID = bluetooth:004C:0000:0000

Then restart Bluetooth and re-pair your AirPods:

  sudo systemctl restart bluetooth
EOF
    fi
}

if [[ "${MODE}" == "uninstall" ]]; then
    echo "Uninstalling ${APP_NAME}..."
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user disable --now "${APP_NAME}.service" >/dev/null 2>&1 || true
    fi
    pkill -x "${APP_NAME}" >/dev/null 2>&1 || true
    rm -f "${BIN_DST}" "${DESKTOP_DST}" "${ICON_DST}" "${SERVICE_DST}"
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user daemon-reload >/dev/null 2>&1 || true
    fi
    update_desktop_caches
    cat <<EOF
Removed ${APP_NAME} binary, desktop entry, icon, and systemd user unit.

Optional manual cleanup (left untouched to avoid changing shared audio/BT settings):
  rm -f "${WIREPLUMBER_DST}" && systemctl --user restart wireplumber
  # Revert DeviceID in /etc/bluetooth/main.conf if you added it for this project.
EOF
    exit 0
fi

for cmd in cargo rustc install; do
    if ! command -v "${cmd}" >/dev/null 2>&1; then
        cat >&2 <<EOF
Error: required command '${cmd}' not found.

Install prerequisites first:
  Fedora:         sudo dnf install rust cargo gcc
  Ubuntu/Pop!_OS: sudo apt install gcc  (plus Rust via https://rustup.rs/)
EOF
        exit 1
    fi
done

echo "Building ${APP_NAME} (release)..."
cargo build --release --manifest-path "${SCRIPT_DIR}/Cargo.toml"

echo "Installing files into ${PREFIX}..."
install -Dm0755 "${SCRIPT_DIR}/target/release/${APP_NAME}" "${BIN_DST}"
install -Dm0644 "${SCRIPT_DIR}/resources/${APP_ID}.desktop" "${DESKTOP_DST}"
install -Dm0644 "${SCRIPT_DIR}/resources/icons/${APP_ID}.svg" "${ICON_DST}"
install -Dm0644 "${SCRIPT_DIR}/resources/systemd/${APP_NAME}.service" "${SERVICE_DST}"
update_desktop_caches

if [[ "${INSTALL_WIREPLUMBER}" -eq 1 ]]; then
    echo "Installing WirePlumber AVRCP drop-in config..."
    install -Dm0644 "${SCRIPT_DIR}/resources/wireplumber/51-bluez-avrcp.conf" "${WIREPLUMBER_DST}"
    if command -v systemctl >/dev/null 2>&1; then
        if systemctl --user restart wireplumber >/dev/null 2>&1; then
            echo "OK: WirePlumber restarted."
        else
            echo "Note: could not restart WirePlumber automatically. Run: systemctl --user restart wireplumber"
        fi
    fi
else
    echo "Skipping WirePlumber AVRCP config (--skip-wireplumber)."
fi

if [[ "${ENABLE_SERVICE}" -eq 1 ]]; then
    if command -v systemctl >/dev/null 2>&1; then
        # Stop any stray non-systemd instance before handing lifecycle to systemd.
        if ! systemctl --user is-active --quiet "${APP_NAME}.service"; then
            pkill -x "${APP_NAME}" >/dev/null 2>&1 || true
        fi
        systemctl --user daemon-reload
        systemctl --user enable "${APP_NAME}.service"
        systemctl --user restart "${APP_NAME}.service"
        echo "OK: ${APP_NAME}.service enabled and started."
    else
        echo "Note: systemctl not found. Start manually with: ${BIN_DST}"
    fi
else
    echo "Skipping systemd service activation (--no-service)."
fi

check_bluez_config

if [[ ":${PATH}:" != *":${BIN_DIR}:"* ]]; then
    echo ""
    echo "Note: ${BIN_DIR} is not in your \$PATH. Add it if you want to run '${APP_NAME}' directly."
fi

echo ""
echo "Done! Check status anytime with: systemctl --user status ${APP_NAME}.service"
