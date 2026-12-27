# List available recipes
default:
    @just --list

# Rebuild the JavaScript runtime that is embedded in the binary
bundle:
    cd runtime && bun install --frozen-lockfile && bun run check && bun run build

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
    bun {{quote(justfile_directory() / 'tools/fidelity.ts')}} {{quote(dump)}} {{quote(build)}}

# Outline every finding of a JSON report in Chromium, as contact sheets for judging them
[no-cd]
shots findings dump build out:
    bun {{quote(justfile_directory() / 'tools/shots.ts')}} {{quote(findings)}} {{quote(dump)}} {{quote(build)}} {{quote(out)}}
