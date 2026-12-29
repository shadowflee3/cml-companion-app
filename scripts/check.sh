#!/usr/bin/env bash
# The checks that need no Windows: formatting, lints for Linux and Windows, the tests of the app and of the page, the
# list of licences, and the script that checks a release.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo clippy --locked --all-targets --no-default-features -- -D warnings
cargo test --locked
node --test scripts/page-tests.mjs
scripts/third-party-notices.py --check
scripts/test-check-release.sh
