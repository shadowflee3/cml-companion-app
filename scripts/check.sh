#!/usr/bin/env bash
# The checks that need no Windows: formatting, lints for Linux and Windows, tests, and the list of licences.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo clippy --locked --all-targets --no-default-features -- -D warnings
cargo test --locked
scripts/third-party-notices.py --check
