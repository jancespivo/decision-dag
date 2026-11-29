# Release Procedure

This document describes the release procedure for `decision-dag`.

## Prerequisites

- Clean `main` branch (`release.toml` allows `main` only)
- Installed tools: `just`, `git-cliff`, and `cargo-release`
- Valid crates.io credentials (`cargo login`)
- Git push access to `origin`

## 1. Verify Build and Tests

Run the formatting, lint, and test recipes before a release:

```bash
just check
just test
```

## 2. Dry Run

Preview the `git-cliff` SemVer bump and crate packaging without publishing:

```bash
just release-dry-run
```

The pre-release hook updates `CHANGELOG.md` during dry runs. Reset `CHANGELOG.md` after the dry run completes:

```bash
git checkout -- CHANGELOG.md
```

## 3. Publish Release

### Standard Interactive Release

Run the release recipe:

```bash
just release
```

This command updates `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md`, creates a release commit and `v<version>` tag, publishes the crate to crates.io, and pushes `main` and the tag to `origin`.

### Non-Interactive Publish with Manual Push

To publish to crates.io and tag locally without pushing to `origin` in the same step, run:

```bash
cargo release <version> --execute --no-confirm --no-push
git push origin main v<version>
```

## 4. Post-Push Verification

Pushing a `v*` tag triggers [`.github/workflows/release.yml`](.github/workflows/release.yml) to build release archives for 5 targets and publish the GitHub Release.

Optionally update the local installed binary:

```bash
cargo install --path .
```

## Configuration Sources

- [`justfile`](justfile): Release and verification recipes
- [`release.toml`](release.toml): `cargo-release` branch, tag, commit, and hook settings
- [`cliff.toml`](cliff.toml): `git-cliff` changelog format and commit parsers
- [`.github/workflows/release.yml`](.github/workflows/release.yml): GitHub Actions release build matrix and release publishing
