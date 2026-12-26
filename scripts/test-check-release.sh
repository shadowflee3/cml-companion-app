#!/usr/bin/env bash
# Tests scripts/check-release.sh with a made-up release and a signing key that only lives while this runs.
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/check-release.sh
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cd "$temp"
hex() { od -An -v -tx1 | tr -d ' \n'; }

openssl genpkey -algorithm ed25519 -out key.pem
public_key=$(openssl pkey -in key.pem -pubout -outform DER | tail -c 32 | hex)
sign() { # version, SHA-256
  printf 'CML-Companion-Release\n%s\n%s' "$1" "$2" >text
  openssl pkeyutl -sign -rawin -inkey key.pem -in text | hex
}

# A repository with version 1.2.3 prepared. Its remote has version 1.2.2.
good_release() {
  rm -rf repo remote
  git init -q --bare remote
  mkdir -p repo/scripts repo/src repo/dist repo/releases/1.2.3
  cp "$script" repo/scripts/
  git -C repo init -q
  git -C repo remote add origin "$temp/remote"
  release_tag v1.2.2
  echo 'version = "1.2.3"' >repo/Cargo.toml
  printf '# Changes\n\n## 1.2.3 (March 4, 2027)\n\n## 1.2.2 (March 1, 2027)\n' >repo/CHANGELOG.md
  echo "const SIGNING_KEY: &str = \"$public_key\";" >repo/src/update.rs
  echo app >repo/dist/cml-companion.exe
  echo setup >repo/dist/CML-Companion-Setup-1.2.3.exe
  echo 'app for Linux' >repo/dist/cml-companion-linux
  echo archive >repo/dist/CML-Companion-1.2.3-linux-x86_64.tar.gz
  list_files
  app=$(sha256sum repo/dist/cml-companion.exe | cut -d' ' -f1)
  linux_app=$(sha256sum repo/dist/cml-companion-linux | cut -d' ' -f1)
  cp repo/dist/SHA256SUMS.txt repo/releases/1.2.3/
  echo Notes >repo/releases/1.2.3/notes.md
  sign 1.2.3 "$app" >repo/releases/1.2.3/cml-companion.exe.sig
  sign 1.2.3 "$linux_app" >repo/releases/1.2.3/cml-companion-linux.sig
}
list_files() {
  (cd repo/dist && sha256sum -- *.exe *.tar.gz cml-companion-linux >SHA256SUMS.txt)
}
release_tag() {
  git -C repo -c user.name=test -c user.email=test@localhost commit -q --allow-empty -m "$1"
  git -C repo push -q origin "HEAD:refs/tags/$1"
}

accepted() { # what is tested, options
  if ! repo/scripts/check-release.sh "${@:2}" >out 2>&1; then
    echo "FAILED: $1"
    cat out
    exit 1
  fi
}
refused() { # what is tested, a part of the message
  if repo/scripts/check-release.sh >out 2>&1 || ! grep -qF -- "$2" out; then
    echo "FAILED: $1"
    cat out
    exit 1
  fi
  [[ ! -e repo/dist/cml-companion.exe.sig && ! -e repo/dist/cml-companion-linux.sig ]]
}

good_release
accepted "a good release"
cmp repo/dist/cml-companion.exe.sig repo/releases/1.2.3/cml-companion.exe.sig
cmp repo/dist/cml-companion-linux.sig repo/releases/1.2.3/cml-companion-linux.sig

good_release
accepted "a good release, in the build of every change" --if-prepared
[[ -e repo/dist/cml-companion.exe.sig ]]

good_release
rm -r repo/releases
refused "nothing prepared" "notes.md is missing"
accepted "nothing prepared, in the build of every change" --if-prepared

good_release
release_tag v1.2.3
refused "a version that is out already" "released already"
accepted "a version that is out already, in the build of every change" --if-prepared

good_release
git -C repo remote set-url origin "$temp/nowhere"
refused "a remote that can't be read" "nowhere"

good_release
rm repo/releases/1.2.3/cml-companion.exe.sig
refused "no signature" "cml-companion.exe.sig is missing"

good_release
rm repo/releases/1.2.3/cml-companion-linux.sig
refused "no signature for Linux" "cml-companion-linux.sig is missing"

good_release
cp repo/releases/1.2.3/cml-companion.exe.sig repo/releases/1.2.3/cml-companion-linux.sig
refused "the signature for Windows on the app for Linux" "cml-companion-linux.sig isn't CML's signature"

good_release
rm repo/dist/cml-companion-linux
list_files 2>out || true
refused "a build without Linux" "other files than expected"

good_release
echo changed >repo/dist/cml-companion.exe
refused "a file that isn't the listed one" "doesn't fit"
list_files
refused "a build that differs from the signed one" "differs from the files that were signed"
cp repo/dist/SHA256SUMS.txt repo/releases/1.2.3/
refused "a signature for another file" "isn't CML's signature"

good_release
echo other >repo/dist/other.exe
refused "a file too many" "other files than expected"

good_release
sign 1.2.2 "$app" >repo/releases/1.2.3/cml-companion.exe.sig
refused "a signature for another version" "isn't CML's signature"

good_release
openssl genpkey -algorithm ed25519 -out key.pem
sign 1.2.3 "$app" >repo/releases/1.2.3/cml-companion.exe.sig
refused "a signature with another key" "isn't CML's signature"
public_key=$(openssl pkey -in key.pem -pubout -outform DER | tail -c 32 | hex)

good_release
echo "not a signature" >repo/releases/1.2.3/cml-companion.exe.sig
refused "a signature file with something else in it" "128 hex characters"

for heading in "1.2.3 (not released yet)" "1.2.4 (March 4, 2027)" "1.2.3"; do
  good_release
  sed -i "s/^## 1\.2\.3.*/## $heading/" repo/CHANGELOG.md
  refused "a changelog that starts with $heading" "CHANGELOG.md starts with"
done

good_release
echo 'version = "1.2.3; true"' >repo/Cargo.toml
refused "an odd version" "not like 1.2.3"

echo "check-release.sh accepts a good release and refuses the others."
