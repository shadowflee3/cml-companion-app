#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES.txt: the packages the app is built from, on Windows and Linux, and their licence texts.

Usage: scripts/third-party-notices.py            writes the file
       scripts/third-party-notices.py --check    only says whether it is up to date
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGETS = {"x86_64-pc-windows-gnu": "Windows", "x86_64-unknown-linux-musl": "Linux"}
LICENCE_NAMES = ("licen", "copying", "copyright", "notice", "unlicense")
LINE = "=" * 78
INTRO = """\
THIRD-PARTY NOTICES

CML Companion is built from the packages below. A few are only in the app for one system, and the list says which. Each
keeps its own licence. The full texts follow the list.
scripts/third-party-notices.py makes this file from Cargo.lock.
"""
OTHER = """\
The app also contains the Rust standard library (MIT OR Apache-2.0, https://github.com/rust-lang/rust). On Windows it
contains parts of the MinGW-w64 runtime (https://www.mingw-w64.org), whose notice is in licenses/MINGW-W64-RUNTIME.txt. On
Linux it contains the C library musl (https://musl.libc.org), whose notice is in licenses/MUSL.txt.
The setup file for Windows is made with NSIS (zlib/libpng licence, https://nsis.sourceforge.io) and contains its plug-ins.
CIG's Star Citizen SDK has its own licence, in licenses/STAR-CITIZEN-DEVELOPER-TERMS.txt.
The page of the Edge screen uses the font Atkinson Hyperlegible Next (SIL Open Font License 1.1), whose licence is in
licenses/ATKINSON-HYPERLEGIBLE-NEXT.txt. Its list of ships, src/edge/page/ships.json, has facts from the Star Citizen Wiki
(https://api.star-citizen.wiki, content under CC BY-SA 4.0), which scripts/ship-list.py put in a shorter form. That file is
under CC BY-SA 4.0 too, and not under this project's MIT licence. The positions of planets and moons in
src/edge/page/bodies.js are from the same wiki, rounded to a metre, and Pyro's turned by 85 degrees. That list is under
CC BY-SA 4.0 as well. So are the places and quantum drives of the star map, src/edge/page/map/places.json and drives.json,
which scripts/place-list.py put in a shorter form. Pyro is turned there in the same way.
The ship drawings of the Edge screen, src/edge/page/sokren, are by Sokren, from SC Telemetry Deck
(https://github.com/Sokren/sc-telemetry-deck). They are under the Mozilla Public License 2.0, in licenses/MPL-2.0.txt, and
not under this project's MIT licence. That folder in this project's repository has their source, with one small change that
holo-mesh.js names at its top. They are fan-made, by eye from pictures of the ships, without any file of the game. The designs
of the ships belong to Cloud Imperium.
"""


def packages_of_the_app(target):
    """The packages the app depends on, without the ones only used for tests or by build.rs."""
    command = ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", target]
    data = json.loads(subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout)
    packages = {package["id"]: package for package in data["packages"]}
    uses = {node["id"]: node["deps"] for node in data["resolve"]["nodes"]}
    found, todo = set(), [data["resolve"]["root"]]
    while todo:
        package = todo.pop()
        if package not in found:
            found.add(package)
            todo += [d["pkg"] for d in uses[package] if any(kind["kind"] is None for kind in d["dep_kinds"])]
    return {i: packages[i] for i in found if (packages[i]["source"] or "").startswith("registry+")}


def packages_with_systems():
    """Each package once, with the system it is only used on, or None when both use it."""
    of = {system: packages_of_the_app(target) for target, system in TARGETS.items()}
    every = {i: package for packages in of.values() for i, package in packages.items()}
    for i, package in sorted(every.items(), key=lambda entry: (entry[1]["name"], entry[1]["version"])):
        systems = [system for system in of if i in of[system]]
        yield package, systems[0] if len(systems) == 1 else None


def licence_files(package):
    folder = Path(package["manifest_path"]).parent
    return sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(LICENCE_NAMES))


def notices():
    listing, texts, without = [], {}, []
    for package, only_on in packages_with_systems():
        name = f"{package['name']} {package['version']}"
        where = f" (only in the {only_on} app)" if only_on else ""
        listing.append(f"- {name}{where}: {package['license']} - {package['repository']}")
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
