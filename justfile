# List available recipes
default:
    @just --list

# Rebuild the JavaScript runtime that is embedded in the binary
bundle:
    cd runtime && bun install --frozen-lockfile && bun build snapshot.ts --target=bun --minify --outfile=dist/snapshot.js

# Install togi into Cargo's bin directory
install:
    cargo install --locked --path .

# Fail when the embedded runtime does not match its source
bundle-check: bundle
    git diff --exit-code -- runtime/dist

# Run formatting, lint, runtime and rule checks
check: bundle-check
    cargo fmt --all -- --check
    cargo clippy --all-targets -- -D warnings
    cargo test

# Compare layout with Chromium for a `togi check --dump` directory. Run where Playwright is installed.
[no-cd]
fidelity dump build:
    bun {{justfile_directory()}}/tools/fidelity.ts {{dump}} {{build}}

# Outline every finding of a JSON report in Chromium, as contact sheets for judging them
[no-cd]
shots findings dump build out:
    bun {{justfile_directory()}}/tools/shots.ts {{findings}} {{dump}} {{build}} {{out}}
