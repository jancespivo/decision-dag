set shell := ["sh", "-eu", "-c"]

setup-hooks:
    git config core.hooksPath .githooks && chmod +x .githooks/commit-msg

check:
    cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo clippy --no-default-features -- -D warnings

test:
    cargo test --no-default-features && cargo test --all-features

release-dry-run:
    ver="$(git-cliff --unreleased --bumped-version)" && ver="${ver#v}" && cargo release "$ver"

release:
    ver="$(git-cliff --unreleased --bumped-version)" && ver="${ver#v}" && cargo release "$ver" --execute
