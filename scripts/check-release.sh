#!/usr/bin/env bash
# Checks a release that is prepared in releases/<version>/ against the files in dist/, and stops at the first thing that
# is wrong. Run scripts/build-windows.sh and scripts/build-linux.sh first. It publishes nothing. The signature files are
# added to dist/ at the end.
#
# With --if-prepared it does nothing when the version in Cargo.toml has no such folder, or is released already.
set -euo pipefail
cd "$(dirname "$0")/.."

stop() {
  echo "STOP: $1" >&2
  exit 1
}

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || stop "the version in Cargo.toml is not like 1.2.3"
prepared=releases/$version
tag=$(git ls-remote --tags origin "refs/tags/v$version")

if [[ ${1:-} == --if-prepared ]] && [[ ! -d $prepared || -n $tag ]]; then
  echo "No new release is prepared."
  exit 0
fi
[[ -z $tag ]] || stop "version $version is released already"
for file in notes.md SHA256SUMS.txt cml-companion.exe.sig cml-companion-linux.sig; do
  [[ -s $prepared/$file ]] || stop "$prepared/$file is missing"
done

heading=$(grep -m1 '^## ' CHANGELOG.md || true)
date='\([A-Z][a-z]+ [0-9]{1,2}, [0-9]{4}\)$'
[[ $heading == "## $version ("* && $heading =~ $date ]] ||
  stop "CHANGELOG.md starts with \"$heading\", not with version $version and its date"

# The build has to give the files that were tested and signed.
expected=$(printf '%s\n' "CML-Companion-Setup-$version.exe" "CML-Companion-$version-linux-x86_64.tar.gz" \
  SHA256SUMS.txt cml-companion.exe cml-companion-linux | LC_ALL=C sort)
found=$(cd dist && find . -type f -printf '%P\n' | LC_ALL=C sort)
[[ $found == "$expected" ]] || stop "dist/ holds other files than expected"
(cd dist && sha256sum --check --strict --quiet SHA256SUMS.txt) ||
  stop "dist/SHA256SUMS.txt doesn't fit the files next to it"
diff <(sort "$prepared/SHA256SUMS.txt") <(sort dist/SHA256SUMS.txt) ||
  stop "this build differs from the files that were signed"

# The same check as in src/update.rs, with the public key from there.
key=$(sed -n 's/^const SIGNING_KEY: &str = "\([0-9a-f]\{64\}\)";$/\1/p' src/update.rs)
[[ -n $key ]] || stop "src/update.rs has no public key"
from_hex() { perl -e 'print pack("H*", shift)' "$1"; }
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
from_hex "302a300506032b6570032100$key" >"$temp/key" # The first part says "an Ed25519 public key follows".
for app in cml-companion.exe cml-companion-linux; do
  sha256=$(sed -n "s/^\([0-9a-f]\{64\}\)  $app$/\1/p" dist/SHA256SUMS.txt)
  [[ -n $sha256 ]] || stop "dist/SHA256SUMS.txt doesn't list $app"
  signature=$(<"$prepared/$app.sig")
  [[ $signature =~ ^[0-9a-f]{128}$ ]] || stop "$app.sig doesn't hold 128 hex characters"
  from_hex "$signature" >"$temp/signature"
  printf 'CML-Companion-Release\n%s\n%s' "$version" "$sha256" >"$temp/text"
  openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$temp/key" \
    -in "$temp/text" -sigfile "$temp/signature" >/dev/null 2>&1 ||
    stop "$app.sig isn't CML's signature for this version and this file"
done

cp "$prepared"/*.sig dist/
echo "Version $version is ready: the build, the signatures and the changelog agree."
