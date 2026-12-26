#!/usr/bin/env bash
# Builds the Linux app, in such a way that the same source always gives the same files.
# Needs Ubuntu 24.04 with rustup, protobuf-compiler and musl-tools.
# Makes dist/cml-companion-linux and dist/CML-Companion-<version>-linux-x86_64.tar.gz, and adds them to
# dist/SHA256SUMS.txt. Run scripts/build-windows.sh first if you want both, because that one empties dist/.
#
# The app holds everything it needs (it is linked to musl, not to the system's C library), so one file works on every
# distribution.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
target=x86_64-unknown-linux-musl
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name=CML-Companion-$version-linux-x86_64

# The paths of the source and of the packages end up in the app, so everyone builds in the same folder.
work=/tmp/cml-companion-build-linux
rm -rf /tmp/cml-companion-build-linux
mkdir -p "$work/src" "$work/cargo" "$work/cml-companion"
cp -r Cargo.toml Cargo.lock build.rs rust-toolchain.toml src examples docs "$work/src/"
unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_TARGET_DIR
export CARGO_HOME="$work/cargo" CARGO_INCREMENTAL=0
# Ubuntu updates its compiler and linker now and then. So this uses the linker that comes with Rust, and the C compiler,
# for the C parts of one package, doesn't write its version into the file.
export RUSTFLAGS="-Clinker=rust-lld -Clinker-flavor=ld.lld -Clink-self-contained=yes"
export CC_x86_64_unknown_linux_musl=musl-gcc CFLAGS_x86_64_unknown_linux_musl=-fno-ident
(cd "$work/src" && cargo build --release --locked --target "$target")

mkdir -p dist
rm -f dist/cml-companion-linux dist/CML-Companion-*-linux-*.tar.gz
cp "$work/src/target/$target/release/cml-companion" dist/cml-companion-linux

# The archive holds the time and the owner of each file, so they all get the same ones: January 1, 2026, and nobody.
cp dist/cml-companion-linux "$work/cml-companion/cml-companion"
cp installer/README-linux.txt "$work/cml-companion/README.txt"
cp -r LICENSE THIRD-PARTY-NOTICES.txt licenses "$work/cml-companion/"
rm "$work/cml-companion/licenses/MINGW-W64-RUNTIME.txt" # Only the Windows app has it.
chmod -R u=rwX,go=rX "$work/cml-companion"
tar --create --format=ustar --sort=name --mtime=@1767225600 --owner=0 --group=0 --numeric-owner \
  --directory="$work" cml-companion | gzip --no-name --best >"$root/dist/$name.tar.gz"
(cd dist && find . -type f ! -name SHA256SUMS.txt ! -name '*.sig' -printf '%P\n' | LC_ALL=C sort | xargs sha256sum -- |
  tee SHA256SUMS.txt)
