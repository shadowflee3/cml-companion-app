#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES.txt: the packages inside the Windows app, and their licence texts.

Usage: scripts/third-party-notices.py            writes the file
       scripts/third-party-notices.py --check    only says whether it is up to date
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-gnu"
LICENCE_NAMES = ("licen", "copying", "copyright", "notice", "unlicense")
LINE = "=" * 78
INTRO = """\
THIRD-PARTY NOTICES

CML Companion for Windows is built from the packages below. Each keeps its own licence. The full texts follow the list.
scripts/third-party-notices.py makes this file from Cargo.lock.
"""
OTHER = """\
The app also contains the Rust standard library (MIT OR Apache-2.0, https://github.com/rust-lang/rust) and parts of the
MinGW-w64 runtime (https://www.mingw-w64.org), whose notice is in licenses/MINGW-W64-RUNTIME.txt.
The setup file is made with NSIS (zlib/libpng licence, https://nsis.sourceforge.io) and contains its plug-ins.
CIG's Star Citizen SDK has its own licence, in licenses/STAR-CITIZEN-DEVELOPER-TERMS.txt.
"""


def packages_in_the_app():
    """The packages that Cargo links into the app, without the ones only used for tests or while building."""
    command = ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", TARGET]
    data = json.loads(subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout)
    packages = {package["id"]: package for package in data["packages"]}
    uses = {node["id"]: node["deps"] for node in data["resolve"]["nodes"]}
    found, todo = set(), [data["resolve"]["root"]]
    while todo:
        package = todo.pop()
        if package not in found:
            found.add(package)
            todo += [d["pkg"] for d in uses[package] if any(kind["kind"] is None for kind in d["dep_kinds"])]
    from_registry = [packages[i] for i in found if (packages[i]["source"] or "").startswith("registry+")]
    return sorted(from_registry, key=lambda p: (p["name"], p["version"]))


def licence_files(package):
    folder = Path(package["manifest_path"]).parent
    return sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(LICENCE_NAMES))


def notices():
    listing, texts, without = [], {}, []
    for package in packages_in_the_app():
        name = f"{package['name']} {package['version']}"
        listing.append(f"- {name}: {package['license']} - {package['repository']}")
        files = licence_files(package)
        if not files:
            without.append(name)
        for file in files:
            text = "\n".join(line.rstrip() for line in file.read_text("utf-8", "replace").strip().splitlines())
            texts.setdefault(text, []).append(f"{name} ({file.name})")
    parts = [INTRO, "\n".join(listing) + "\n", OTHER]
    if without:
        parts.append("These packages came without a licence file, so only the list above names their licence:\n"
                     + "\n".join(without) + "\n")
    for text, users in sorted(texts.items(), key=lambda item: item[1]):
        parts.append(f"{LINE}\nApplies to:\n" + "\n".join(f"  {user}" for user in users) + f"\n{LINE}\n\n{text}\n")
    return "\n".join(parts)


def main():
    file = ROOT / "THIRD-PARTY-NOTICES.txt"
    text = notices()
    if "--check" not in sys.argv:
        file.write_text(text, "utf-8")
    elif file.read_text("utf-8") != text:
        sys.exit(f"{file.name} is out of date. Run scripts/third-party-notices.py")


if __name__ == "__main__":
    main()
