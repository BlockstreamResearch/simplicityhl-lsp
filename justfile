lockfile := "existing"

# List the recipes.
default:
    @just --list

# Install tools for CI check
install:
    cargo install \
      --git https://github.com/rust-bitcoin/rust-bitcoin-maintainer-tools \
      --rev "$(cat rbmt-version)" \
      cargo-rbmt \
      --locked
    cargo install cargo-hack --version 0.6.46 --locked
    cargo install cargo-deny --version 0.22.2 --locked

# Run the local CI checks.
ci: test-all lint docs fmt-check hack-check deny-check

# Install the toolchains this repo pins (stable, nightly, MSRV).
toolchains:
    cargo rbmt toolchains

# Test on stable and MSRV, as CI does.
test-all: (test "stable") (test "msrv")

# Test on a single toolchain: `just test stable`.
test toolchain:
    cargo rbmt --lock-file {{lockfile}} test --toolchain {{toolchain}}

# Workspace-wide clippy bundle rbmt runs (stricter than a bare `cargo clippy`).
lint:
    cargo rbmt --lock-file {{lockfile}} lint

# Doc build (stable) + docs.rs-style build (nightly).
docs:
    cargo rbmt --lock-file {{lockfile}} docs
    cargo rbmt --lock-file {{lockfile}} docsrs

# Check formatting without modifying files.
fmt-check:
    cargo rbmt fmt --check

# Reformat the tree.
fmt:
    cargo rbmt fmt

# Check default features and workspace feature combinations.
hack-check:
    cargo hack check
    cargo hack check --feature-powerset --no-dev-deps --workspace

# Check dependency bans, licenses, and sources.
deny-check:
    cargo deny check bans licenses sources

# Check dependencies for security advisories.
deny-advisories:
    cargo deny check advisories

# Uninstall the Cargo tools for CI checks.
uninstall:
    cargo uninstall cargo-rbmt cargo-hack cargo-deny

# Remove Cargo build artifacts.
clean:
    cargo clean
