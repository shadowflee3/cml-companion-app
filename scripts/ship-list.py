#!/usr/bin/env python3
"""Makes src/edge/page/ships.json: what each ship is built from, for the hologram on the Edge screen.

    scripts/ship-list.py

The facts are a ship's size, and its engines, guns and components with the side they sit on. They come from the Star
Citizen Wiki API (https://api.star-citizen.wiki), which reads them from the game. No model or picture of a ship is
fetched. The build doesn't run this: run it by hand after a patch with new ships. It reads one page for each ship, at most
40 a minute, so it takes about 8 minutes.
"""

import json
import re
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

API = "https://api.star-citizen.wiki/api/vehicles"
AGENT = "CML Companion ship list (non-commercial Star Citizen fan app)"
OUT = Path(__file__).resolve().parent.parent / "src/edge/page/ships.json"
PAUSE_S = 1.5
# Entries that nobody can fly: shop displays, test and AI ships, and modules.
SKIP = re.compile(
    r"_Display($|_)|(^|_)(test|debug|template|dummy|ai|npc|tutorial|placeholder|unmanned)(_|$)|_TEMP_|_Boarded_|_Module$",
    re.IGNORECASE,
)

# Words in the game's own names for the places on a ship, and the side they mean.
SIDES = {
    "left": "left", "l": "left", "port": "left", "right": "right", "r": "right", "starboard": "right",
    "fl": "front left", "fr": "front right", "rl": "rear left", "rr": "rear right", "bl": "rear left",
    "br": "rear right", "top": "top", "upper": "top", "dorsal": "top", "bottom": "bottom", "bot": "bottom",
    "lower": "bottom", "belly": "bottom", "ventral": "bottom", "chin": "front bottom", "front": "front",
    "nose": "front", "fore": "front", "forward": "front", "cockpit": "front", "bridge": "front", "rear": "rear",
    "back": "rear", "aft": "rear", "tail": "rear", "mid": "mid", "middle": "mid", "center": "mid", "centre": "mid",
    "spinal": "mid top", "wing": "wing", "wingtip": "wing tip", "tip": "tip", "outer": "tip", "pylon": "wing",
}  # fmt: skip
# The wiki's types of parts, and the kind that schematic.js draws.
KINDS = {
    "PowerPlant": "plant", "Cooler": "cooler", "Shield": "shield", "QuantumDrive": "drive", "Radar": "radar",
    "LifeSupportGenerator": "life", "GravityGenerator": "gravity", "FuelTank": "tank", "ExternalFuelTank": "pod",
    "QuantumFuelTank": "qtank", "MissileLauncher": "missile", "BombLauncher": "missile", "WeaponGun": "gun",
}  # fmt: skip
TURRETS = {"Turret", "TurretBase", "UtilityTurret", "WeaponMount"}
TOOLS = {"WeaponMining", "SalvageHead", "TractorBeam", "TowingBeam", "SalvageFieldEmitter"}


def read(url):
    """Reads one page of the API. Waits after each, and longer when the API asks for that."""
    for attempt in range(1, 5):
        try:
            request = urllib.request.Request(url, headers={"Accept": "application/json", "User-Agent": AGENT})
            with urllib.request.urlopen(request, timeout=60) as answer:
                body = json.load(answer)
            time.sleep(PAUSE_S)
            return body
        except urllib.error.HTTPError as error:
            if error.code == 404:
                return None
            time.sleep(60 if error.code == 429 else 5 * attempt)
        except (urllib.error.URLError, TimeoutError, json.JSONDecodeError):
            time.sleep(5 * attempt)
    sys.exit(f"{url} doesn't answer.")


def number(value):
    try:
        value = float(value)
    except (TypeError, ValueError):
        return None
    return int(value) if value.is_integer() else value


def sides(name):
    """hardpoint_gun_left_wing -> "left wing". Empty when the name doesn't tell."""
    words = re.split(r"[^a-z]+", re.sub(r"([a-z])([A-Z])", r"\1_\2", name).lower())
    return " ".join(dict.fromkeys(" ".join(SIDES[w] for w in words if w in SIDES).split()))


def item_name(port):
    name = str((port.get("equipped_item") or {}).get("name") or "").strip()
    return "" if re.search(r"PLACEHOLDER|^internal tank$|^radar$", name, re.IGNORECASE) else name[:60]


def ports_in(port):
    for inner in port.get("ports") or []:
        yield inner
        yield from ports_in(inner)


def part(port):
    """One port of the ship as [kind, sides, name, size, number of guns], or None if it isn't drawn."""
    place = str(port.get("name") or "")
    kind, low = port.get("type") or "", place.lower()
    name, size, guns = item_name(port), number(port.get("installed_size")), 0
    if kind in ("MainThruster", "ManneuverThruster"):
        name = ""
        draw = "retro" if "retro" in low else "vtol" if "vtol" in low else "main" if kind == "MainThruster" else "mav"
    elif kind == "Radar" and "_cab_" in low:
        return None  # The radar of a turret's own seat is not the ship's.
    elif kind in KINDS:
        draw = KINDS[kind]
    elif kind in TURRETS:
        inside = list(ports_in(port))
        held = [p for p in inside if p.get("type") == "WeaponGun"]
        tool = next((p for p in inside if p.get("type") in TOOLS), None)
        if held:
            guns = len(held)
            draw = "gun" if guns == 1 and "turret" not in low else "turret"
        elif tool:
            draw = "tool"
        else:
            return None
        name, size = item_name((held or [tool])[0]), number((held or [tool])[0].get("installed_size"))
    elif kind in TOOLS:
        draw = "tool"
    elif kind == "Container" and not re.search("module|stored", low):
        draw = "pod"
    elif not kind and "gravity_generator" in low:
        draw, name = "gravity", ""
    else:
        return None
    line = [draw, sides(place), name, size or 0, guns]
    while line[-1] in ("", 0):
        line.pop()
    return line


def hull_words(parts):
    for piece in parts or []:
        yield str(piece.get("name") or "").lower()
        yield from hull_words(piece.get("children"))


def job(ship):
    text = f"{ship.get('career')} {ship.get('role')}".lower()
    if re.search(r"combat|fighter|bomber|gun ?ship|frigate|corvette|military", text):
        return "fight"
    if re.search(r"industr|mining|salvage|refuel|repair|construct", text):
        return "work"
    return "carry" if re.search(r"transport|freight|cargo|carrier|haul", text) else "other"


def entry(ship, classes):
    """What the hologram needs of one ship, or None when its size isn't known."""
    size = ship.get("sizes") or ship.get("dimension") or {}
    size = [number(size.get("length")), number(size.get("beam") or size.get("width")), number(size.get("height"))]
    if not all(size):
        return None
    parts = [p for p in map(part, ship.get("ports") or []) if p][:160]
    words = list(hull_words(ship.get("parts")))
    wheels = sum(w.startswith("wheel") for w in words)
    hull = [w for w in words if not w.startswith("$") and not re.search("decal|gear|door|flap|hardpoint", w)]
    wings = [w for w in hull if "wing" in w and not re.search("rear|front|small|belly|tip", w)]
    four = any(re.search("top|upper", w) for w in wings) and any(re.search("bot|lower", w) for w in wings)
    two = wings or any(len(p) > 1 and "wing" in p[1].split() for p in parts)
    return {
        "name": ship.get("game_name") or ship.get("name") or "",
        "classes": classes,
        "size": size,
        "job": job(ship),
        "ground": bool(ship.get("is_vehicle") or ship.get("is_gravlev") or wheels > 1),
        "cargo": number(ship.get("cargo_capacity")) or 0,
        "wings": 4 if four else 2 if two else 0,
        "fins": min(4, sum(bool(re.search(r"rudder|tail(?!flap)|(^|_)fin(_|$)", w)) for w in hull)),
        "wheels": min(8, wheels),
        "parts": parts,
    }


def main():
    listed, page, last = [], 1, 1
    while page <= last:
        body = read(f"{API}?page%5Bsize%5D=50&page%5Bnumber%5D={page}")
        listed += body["data"]
        last = body["meta"]["last_page"]
        page += 1
    # Paints and event versions of a ship have its name. The shortest class name is the ship itself.
    by_name = {}
    for ship in listed:
        if ship.get("class_name") and not SKIP.search(ship["class_name"]):
            by_name.setdefault(ship.get("game_name") or ship["name"], []).append(ship)
    found, versions = [], set()
    for name, ships in sorted(by_name.items()):
        ships.sort(key=lambda s: (len(s["class_name"]), s["class_name"]))
        body = read(f"{API}/{ships[0]['uuid']}")
        made = body and entry(body["data"], [s["class_name"] for s in ships])
        if made:
            found.append(made)
            versions.add(str(body["data"].get("version")))
        print(f"{len(found)} of {len(by_name)}: {name}{'' if made else ' (left out: no size)'}", flush=True)
    lines = ",\n".join(json.dumps(ship, ensure_ascii=False, separators=(",", ":")) for ship in found)
    OUT.write_text(f"[\n{lines}\n]\n", encoding="utf-8")
    print(f"{OUT}: {len(found)} ships, game version {', '.join(sorted(versions))}")


if __name__ == "__main__":
    main()
