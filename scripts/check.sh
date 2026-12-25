#!/bin/sh
# Everything a change must pass, as the pre-push hook and the CI run it.
set -eu
cd "$(dirname "$0")/.."

if ! cargo deny --version >/dev/null 2>&1; then
  echo "cargo-deny is missing: cargo install --locked cargo-deny" >&2
  exit 1
fi

cargo fmt --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-features --locked
# Without `fetch` too: what most servers build.
cargo clippy --locked -- -D warnings
cargo deny --all-features check

# The pre-push hook skips a tree that passed here; only a clean tree has a commit to match.
if [ -z "$(git status --porcelain 2>/dev/null)" ]; then
  git rev-parse 'HEAD^{tree}' >"$(git rev-parse --git-path check-ok)"
fi
