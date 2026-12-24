#!/usr/bin/env bash
# Builds the Windows app on Ubuntu 24.04 so that the same source always gives the same file.
# Needs: rustup, protobuf-compiler, gcc-mingw-w64-x86-64, and for the setup file nsis (3.09).
# Usage: scripts/build-windows.sh            (app, and the setup file when makensis is installed)
# Output: dist/cml-companion.exe, dist/CML-Companion-Setup-<version>.exe, dist/SHA256SUMS
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
target=x86_64-pc-windows-gnu
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

# The folder names end up in the file, so everyone builds in the same place. The build time is left out.
work=/tmp/cml-companion-build
mkdir -p "$work/src" "$work/cargo"
find "$work/src" -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} +
cp -r Cargo.toml Cargo.lock build.rs rust-toolchain.toml src "$work/src/"
export CARGO_HOME="$work/cargo" CARGO_INCREMENTAL=0 RUSTFLAGS="-Clink-arg=-Wl,--no-insert-timestamp"
unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_TARGET_DIR
(cd "$work/src" && cargo build --release --locked --target "$target")
out="$work/src/target/$target/release"

rm -rf dist && mkdir dist
cp "$out/cml-companion.exe" dist/
if command -v makensis >/dev/null; then
  cp "$(ls -t "$out"/build/cml-companion-*/out/app.ico | head -1)" dist/app.ico
  # Fixed file times, so the setup file is the same every time too.
  export SOURCE_DATE_EPOCH=1767225600
  find dist licenses LICENSE THIRD-PARTY-NOTICES.txt -exec touch -d "@$SOURCE_DATE_EPOCH" {} +
  makensis -V2 -DVERSION="$version" -DEXE="$root/dist/cml-companion.exe" -DICON="$root/dist/app.ico" \
    -DROOT="$root" -DOUT="$root/dist/CML-Companion-Setup-$version.exe" installer/cml-companion.nsi
  rm dist/app.ico
fi
(cd dist && sha256sum ./*.exe | tee SHA256SUMS)
