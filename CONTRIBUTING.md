# Contributing to togi

## Prerequisites

- Rust stable (edition 2024), Bun at the version in `.bun-version`, and `just`.

## Development checks

Run before opening a pull request:

```bash
just check
```

After editing `runtime/snapshot.ts` or its dependencies, run `just bundle`.
Commit `runtime/dist/snapshot.js` separately. CI checks that it matches.

Bun applies the versioned happy-dom patch in `runtime/patches/` on install.
When updating happy-dom, check which fixes are still needed with the
snapshot tests. Rebuild the worker before testing. Replaying old HTML
does not run the worker.

## Rules

- Every rule needs a fixture in `src/fixtures.rs`: a defect it must report and the near misses it
  must leave alone.
- When you fix a false positive, add it as a near miss first and watch the test fail.
- Judge new findings on a real build with `just shots`, and update the table in `README.md` when
  the measured accuracy changes.

## Releases

1. Set the version in `Cargo.toml`, run `cargo check`, and commit `Cargo.toml` and `Cargo.lock` as
   `release: vX.Y.Z`.
2. Create a signed annotated tag `vX.Y.Z` on that commit and push both.
3. The release workflow builds Linux x64, Linux arm64 and macOS arm64 archives with checksums and
   publishes the GitHub release.
