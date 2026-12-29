name := 'cosmic-airpods'
appid := 'io.github.ice.CosmicAirpods'
prefix := env('PREFIX', env('HOME') / '.local')
rootdir := env('DESTDIR', '')

base-dir := absolute_path(clean(rootdir / prefix))
cargo-target-dir := env('CARGO_TARGET_DIR', 'target')
bin-dst := base-dir / 'bin' / name
desktop-dst := base-dir / 'share' / 'applications' / appid + '.desktop'
icon-dst := base-dir / 'share' / 'icons' / 'hicolor' / 'scalable' / 'apps' / appid + '.svg'
autostart-dst := env('XDG_CONFIG_HOME', env('HOME') / '.config') / 'autostart' / appid + '.desktop'
wireplumber-dst := env('HOME') / '.config' / 'wireplumber' / 'wireplumber.conf.d' / '51-bluez-avrcp.conf'

# Default recipe builds the release binary
default: build-release

# Clean build artifacts
clean:
    cargo clean

# Compile debug profile
build-debug *args:
    cargo build {{args}}

# Compile release profile
build-release *args:
    cargo build --release {{args}}

# Run formatting, clippy (warnings as errors), and unit tests
check:
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test

# Run tests only
test *args:
    cargo test {{args}}

# Run the background daemon with debug logging
run *args:
    env RUST_LOG=cosmic_airpods=debug,warn RUST_BACKTRACE=1 cargo run --release {{args}}

# Install binary, desktop entry, icon, and XDG autostart entry
install: build-release
    install -Dm0755 {{ cargo-target-dir / 'release' / name }} {{bin-dst}}
    install -Dm0644 resources/{{appid}}.desktop {{desktop-dst}}
    sed -i "s|^Exec=.*|Exec={{bin-dst}}|" {{desktop-dst}}
    install -Dm0644 resources/icons/{{appid}}.svg {{icon-dst}}
    mkdir -p "$(dirname "{{autostart-dst}}")"
    sed "s|^Exec=.*|Exec={{bin-dst}}|" resources/{{appid}}.desktop > {{autostart-dst}}
    printf 'X-GNOME-Autostart-enabled=true\n' >> {{autostart-dst}}
    chmod 0644 {{autostart-dst}}
    -gtk-update-icon-cache -f -t {{base-dir / 'share' / 'icons' / 'hicolor'}} 2>/dev/null || true
    -update-desktop-database {{base-dir / 'share' / 'applications'}} 2>/dev/null || true

# Uninstall installed files
uninstall:
    rm -f {{bin-dst}} {{desktop-dst}} {{icon-dst}} {{autostart-dst}}

# Install WirePlumber AVRCP dummy player configuration and restart WirePlumber
install-wireplumber:
    install -Dm0644 resources/wireplumber/51-bluez-avrcp.conf {{wireplumber-dst}}
    systemctl --user restart wireplumber
