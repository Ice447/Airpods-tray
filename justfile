# Default recipe builds the release binary
default: build-release

# Clean build artifacts
clean:
    cargo clean

# Compile debug profile
build-debug *args:
    cargo build {{args}}

# Compile release profile (strip local $HOME paths from binary)
build-release *args:
    RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build" cargo build --release {{args}}

# Build an RPM package using cargo-generate-rpm
build-rpm: build-release
    cargo generate-rpm

# Build a DEB package using cargo-deb
build-deb: build-release
    cargo deb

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
