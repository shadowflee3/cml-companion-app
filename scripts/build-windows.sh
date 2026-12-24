#!/usr/bin/env bash
# Builds the Windows app, in such a way that the same source always gives the same files.
# Needs Ubuntu 24.04 with rustup, protobuf-compiler, gcc-mingw-w64-x86-64 and nsis.
# Makes dist/cml-companion.exe, dist/CML-Companion-Setup-<version>.exe and dist/SHA256SUMS.txt.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
target=x86_64-pc-windows-gnu
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

# The paths of the source and of the packages end up in the .exe, so everyone builds in the same folder.
work=/tmp/cml-companion-build
rm -rf /tmp/cml-companion-build
mkdir -p "$work/src" "$work/cargo"
cp -r Cargo.toml Cargo.lock build.rs rust-toolchain.toml src examples docs "$work/src/"
unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_TARGET_DIR
export CARGO_HOME="$work/cargo" CARGO_INCREMENTAL=0
# The linker would write the build time into the file.
export RUSTFLAGS="-Clink-arg=-Wl,--no-insert-timestamp"
(cd "$work/src" && cargo build --release --locked --target "$target")

rm -rf dist
mkdir dist
cp "$work/src/target/$target/release/cml-companion.exe" dist/
cp "$work/src/target/$target/release/build/cml-companion-"*/out/app.ico "$work/app.ico"

# The setup file holds the time of each file in it, so they all get the same one: January 1, 2026.
export SOURCE_DATE_EPOCH=1767225600
mkdir "$work/setup"
cp -r dist/cml-companion.exe LICENSE THIRD-PARTY-NOTICES.txt licenses "$work/setup/"
find "$work/setup" -exec touch -d "@$SOURCE_DATE_EPOCH" {} +
makensis -V2 -DVERSION="$version" -DFILES="$work/setup" -DICON="$work/app.ico" \
  -DOUT="$root/dist/CML-Companion-Setup-$version.exe" installer/cml-companion.nsi
(cd dist && sha256sum -- *.exe | tee SHA256SUMS.txt)
