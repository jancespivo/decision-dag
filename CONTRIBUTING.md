# Contributing to decision-dag

## Commit Messages

All commits must follow the [Conventional Commits](https://www.conventionalcommits.org/) specification:

```text
<type>[optional (scope)][optional !]: <description>
```

Allowed commit types:

- `feat`: Add a new feature.
- `fix`: Correct a bug.
- `docs`: Update documentation only.
- `refactor`: Change code structure without a feature or bug fix.
- `perf`: Improve performance.
- `test`: Add or update tests.
- `ci`: Update continuous integration configuration or scripts.
- `chore`: Perform maintenance tasks that do not modify source or test behavior.

Rules for commit headers:

- Include an optional `(scope)` to identify the affected module (for example, `feat(mcp): add analyze tool`).
- Append `!` before `:` to mark a breaking change (for example, `feat!: change manifest schema`).
- Keep the description concise and write it in the imperative mood.

## Local Git Hooks

Enable the repository `commit-msg` hook so Git checks your commit messages locally before each commit.

Run the `just` recipe:

```bash
just setup-hooks
```

Alternatively, configure Git directly:

```bash
git config core.hooksPath .githooks
```

## Local Checks

Run all formatting, lint, and test checks before you push changes:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo test --no-default-features
```

## Releases

Releases use `git-cliff` to generate `CHANGELOG.md` and `cargo-release` to bump versions, create tags, and publish the crate.

Preview the release steps without making changes:

```bash
just release-dry-run
```

Execute the release:

```bash
just release
```
