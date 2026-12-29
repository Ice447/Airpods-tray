name := 'cosmic-airpods'
appid := 'io.github.ice.CosmicAirpods'
prefix := env('PREFIX', env('HOME') / '.local')
base-dir := absolute_path(clean(prefix))
bin-dst := base-dir / 'bin' / name
desktop-dst := base-dir / 'share' / 'applications' / appid + '.desktop'
icon-dst := base-dir / 'share' / 'icons' / 'hicolor' / 'scalable' / 'apps' / appid + '.svg'
autostart-dst := env('XDG_CONFIG_HOME', env('HOME') / '.config') / 'autostart' / appid + '.desktop'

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

# Build an RPM package using cargo-generate-rpm
build-rpm: build-release
    cargo generate-rpm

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

# Remove a previous local (~/.local) installation
uninstall:
    pkill -x {{name}} 2>/dev/null || true
    rm -f {{bin-dst}} {{desktop-dst}} {{icon-dst}} {{autostart-dst}}
    -gtk-update-icon-cache -f -t {{base-dir / 'share' / 'icons' / 'hicolor'}} 2>/dev/null || true
    -update-desktop-database {{base-dir / 'share' / 'applications'}} 2>/dev/null || true
