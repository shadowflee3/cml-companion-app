#!/usr/bin/env python3
"""Makes src/edge/page/map/places.json and drives.json: what the star map draws, and how fast ships jump.

    scripts/place-list.py

The facts come from the Star Citizen Wiki API (https://api.star-citizen.wiki, content under CC BY-SA 4.0), which reads them
from the game. The build doesn't run this: run it by hand after a patch with new places. It makes about 15 requests.
"""

import json
import math
import re
import time
import urllib.parse
import urllib.request
from pathlib import Path

API = "https://api.star-citizen.wiki/api"
AGENT = "CML Companion place list (non-commercial Star Citizen fan app)"
PAGE = Path(__file__).resolve().parent.parent / "src/edge/page"
PAUSE_S = 1.5

SYSTEMS = ["stanton", "pyro", "nyx"]
# The wiki's Pyro is turned by 85 degrees against the game's own axes, so this turns it back. Distances are the same either way.
TURN = {"pyro": math.radians(-85)}
BODIES = {"Star": "star", "Planet": "planet", "Moon": "moon"}
KINDS = {
    **BODIES, "LandingZone": "city", "Manmade": "station", "Manmade_VisibleOnInteraction": "station", "Outpost": "outpost",
    "NavPoint": "outpost", "Asteroid_ValidQT": "asteroid",
}  # fmt: skip
# Left out: places that the game itself hides, and event stands, which come and go and all have one name.
SKIP = re.compile(r"^(RSI Event Platform|<= UNINITIALIZED =>)$")
# This one leads to a system that isn't in the game yet.
CLOSED = {"Terra Gateway"}


def read(path, **query):
    url = f"{API}/{path}?{urllib.parse.urlencode(query)}"
    request = urllib.request.Request(url, headers={"Accept": "application/json", "User-Agent": AGENT})
    with urllib.request.urlopen(request, timeout=90) as answer:
        body = json.load(answer)
    time.sleep(PAUSE_S)
    return body


def read_all(path, **query):
    found, page = [], 1
    while True:
        body = read(path, **{"page[size]": 200, "page[number]": page, **query})
        found += body["data"]
        if page >= body["meta"]["last_page"]:
            return found
        page += 1


def kind_of(place):
    name, kind = place["name"], KINDS.get(place["type"])
    if name.endswith(" Gateway"):
        return "gateway"
    if name.startswith("Comm Array "):
        return "relay"
    return "city" if name == "Levski" else kind


def kilometres(place):
    x, y, z, turn = place["x"], place["y"], place["z"], TURN.get(place["system"], 0)
    x, y = x * math.cos(turn) - y * math.sin(turn), x * math.sin(turn) + y * math.cos(turn)
    return [round(each / 1000) for each in (x, y, z)]


def make_places():
    facts = {place["uuid"]: place for place in read_all("locations")}
    every = {place["uuid"]: place for place in read("locations/positions")["data"]}

    def is_wanted(place):
        is_shown = place["type"] == "Star" or (place["qt_valid"] and not place["hidden"])
        return is_shown and kind_of(place) and not SKIP.match(place["name"]) and place["name"] not in CLOSED

    order = list(KINDS)
    wanted = sorted(
        (place for place in every.values() if is_wanted(place)),
        key=lambda place: (SYSTEMS.index(place["system"]), order.index(place["type"]), place["name"]),
    )
    number = {place["uuid"]: i for i, place in enumerate(wanted)}
    lines = []
    for place in wanted:
        jump = facts.get(place["uuid"], {}).get("quantum_travel") or {}
        parent = every.get(place["parent_uuid"])
        # Pyro IV is a planet to the wiki, and goes round Pyro V.
        line = [
            place["name"].replace('"', ""), kind_of(place), SYSTEMS.index(place["system"]),
            number.get(place["parent_uuid"], -1) if parent else -1, *kilometres(place),
        ]  # fmt: skip
        if place["type"] in BODIES:
            fact = facts[place["uuid"]]
            line += [round(each / 1000) for each in (fact["size"], jump["arrival_radius"], jump["obstruction_radius"])]
            ring = fact["asteroid_ring"]
            line += [round(ring["inner_radius"] / 1000), round(ring["outer_radius"] / 1000)] if ring else []
        lines.append(line)
    return on_the_right_ball(lines)


def on_the_right_ball(lines):
    """The wiki names the wrong moon for some places on the ground. Their position says whose ground it is."""
    bodies = [(i, line) for i, line in enumerate(lines) if line[1] in ("planet", "moon")]

    def height(line, body):
        return math.dist(line[4:7], body[4:7]) / body[7]

    for line in lines:
        if line[1] in ("city", "outpost") and line[3] >= 0 and lines[line[3]][1] in ("planet", "moon"):
            if height(line, lines[line[3]]) > 1.2:
                line[3] = min((height(line, body), i) for i, body in bodies if body[2] == line[2])[1]
    return lines


def make_drives():
    drives = []
    for item in read_all("vehicle-items", **{"filter[type]": "QuantumDrive"}):
        jump = item["quantum_drive"]["standard_jump"]
        speeds = [jump["drive_speed"], jump["stage_one_accel_rate"], jump["stage_two_accel_rate"]]
        name = item["name"].replace(" Quantum Drive", "")
        drives.append([name, item["size"], *(round(each / 1000) for each in speeds), jump["spool_up_time"], jump["cooldown_time"]])
    drives.sort(key=lambda drive: (drive[1], drive[0]))
    names = [drive[0] for drive in drives]
    ships = {}
    for ship in json.loads((PAGE / "ships.json").read_text()):
        stock = next((part[2] for part in ship["parts"] if part[0] == "drive"), None)
        for each in ship["classes"]:
            if stock in names:
                ships[each] = names.index(stock)
    return {"drives": drives, "ships": dict(sorted(ships.items()))}


def write(name, text):
    (PAGE / "map" / name).write_text(text)
    print(name, len(text), "bytes")


def dense(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


if __name__ == "__main__":
    write("places.json", "[\n" + ",\n".join(map(dense, make_places())) + "\n]\n")
    write("drives.json", dense(make_drives()) + "\n")
