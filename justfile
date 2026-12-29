name := 'cosmic-airpods'
appid := 'io.github.ice.CosmicAirpods'
prefix := env('PREFIX', env('HOME') / '.local')
rootdir := env('DESTDIR', '')

base-dir := absolute_path(clean(rootdir / prefix))
cargo-target-dir := env('CARGO_TARGET_DIR', 'target')
bin-dst := base-dir / 'bin' / name
desktop-dst := base-dir / 'share' / 'applications' / appid + '.desktop'
icon-dst := base-dir / 'share' / 'icons' / 'hicolor' / 'scalable' / 'apps' / appid + '.svg'
service-dst := env('HOME') / '.config' / 'systemd' / 'user' / name + '.service'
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

# Install binary, desktop entry, icon, and systemd user unit
install: build-release
    install -Dm0755 {{ cargo-target-dir / 'release' / name }} {{bin-dst}}
    install -Dm0644 resources/{{appid}}.desktop {{desktop-dst}}
    install -Dm0644 resources/icons/{{appid}}.svg {{icon-dst}}
    install -Dm0644 resources/systemd/{{name}}.service {{service-dst}}
    -gtk-update-icon-cache -f -t {{base-dir / 'share' / 'icons' / 'hicolor'}} 2>/dev/null || true
    -update-desktop-database {{base-dir / 'share' / 'applications'}} 2>/dev/null || true

# Uninstall installed files
uninstall:
    rm -f {{bin-dst}} {{desktop-dst}} {{icon-dst}} {{service-dst}}

# Enable and start the systemd user background service
enable-service:
    systemctl --user daemon-reload
    systemctl --user enable --now {{name}}.service

# Stop and disable the systemd user background service
disable-service:
    systemctl --user disable --now {{name}}.service

# Install WirePlumber AVRCP dummy player configuration and restart WirePlumber
install-wireplumber:
    install -Dm0644 resources/wireplumber/51-bluez-avrcp.conf {{wireplumber-dst}}
    systemctl --user restart wireplumber
