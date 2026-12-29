#!/usr/bin/env python3
"""Tries the finished app on Linux: install, pairing, the keyring, the tray menu, the window, the Edge screen, a session, a
bad update, a desktop without a tray, removal. GitHub runs it after each build.

    dbus-run-session -- /usr/bin/python3 scripts/test-on-linux.py dist/cml-companion-linux

It needs the packages python3-dbus, python3-gi and gnome-keyring. The app runs with a home folder of its own, so this
changes nothing of yours. The keyring is a real one. The tray, the messages, the browser and CML.tools are small stand-ins,
so nothing goes to the real site.
"""
import atexit
import base64
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

APP = Path(sys.argv[1]).resolve()
PASSPHRASE = "only-a-test-passphrase"
FAKE_UPDATE = b"\x7fELF, but not an app"
WATCHER = "org.kde.StatusNotifierWatcher"
MESSAGES = "org.freedesktop.Notifications"
MENU = "com.canonical.dbusmenu"
PROPERTIES = "org.freedesktop.DBus.Properties"


def check(condition, what):
    if not condition:
        sys.exit(f"FAILED: {what}")
    print(f"ok  {what}")


def wait_for(condition, what, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = condition()
        if result:
            print(f"ok  {what}")
            return result
        time.sleep(0.1)
    print("    messages:", desktop.messages[-3:], "\n    requests:", [r["path"] for r in requests[-5:]])
    sys.exit(f"FAILED: {what} (waited {seconds} seconds)")


# ---- The stand-in for CML.tools ----

requests = []


class Way:
    """One of the two connections that go on: `says` is what the site says there, `lines` is what the app sends for it."""

    def __init__(self, *says):
        self.says, self.lines, self.open = says, [], 0


WAYS = {
    # Somebody has the member's readings open, and asks for 20 a second.
    "/api/companion/live": Way({"watch": True, "every": 50}),
    "/api/companion/edge": Way({"screens": 1}),
}


class Site(BaseHTTPRequestHandler):
    polls = 0

    def talk(self, way):
        """An answer that goes on until the app leaves."""
        self.send_response(200)
        self.end_headers()
        way.open += 1
        try:
            for line in {"ticket": "a-ticket", "lines": True}, *way.says:
                self.wfile.write(json.dumps(line).encode() + b"\n")
            while True:
                time.sleep(0.2)
                self.wfile.write(json.dumps({"got": len(way.lines)}).encode() + b"\n")
        except OSError:
            pass
        way.open -= 1

    def do_PUT(self):
        """Readings, one a line: some with a length, or a long request in chunks."""
        way = WAYS[self.path]
        if self.headers.get("transfer-encoding") == "chunked":
            while length := int(self.rfile.readline() or b"0", 16):
                way.lines.append(self.rfile.read(length).decode())
                self.rfile.readline()
        else:
            way.lines.append(self.rfile.read(int(self.headers["content-length"])).decode())
        self.send_response(204)
        self.end_headers()

    def answer(self):
        path, _, query = self.path.partition("?")
        body = self.rfile.read(int(self.headers.get("content-length", 0))).decode()
        requests.append({"path": path, "query": query, "auth": self.headers.get("authorization"), "body": body})
        if path in WAYS:
            return self.talk(WAYS[path])
        if path == "/api/companion/download":
            return self.send(FAKE_UPDATE)
        answers = {
            "/api/companion/pair/start": {"code": "ABCD2345", "poll_secret": "s", "pair_url": f"{SITE}/pair"},
            "/api/companion/config":
                {"uploads_enabled": True, "sharing": True, "share_mode": "always", "upload_interval_s": 5},
            "/api/companion/side": {"ok": True, "key": "cmls_test"},
            "/api/side": {"ok": True, "people": 3},
            "/api/companion/ingest": {"stored": 1, "snapshot": True},
            # An update whose signature is not CML's.
            "/api/companion/latest": {
                "version": "99.0.0", "system": "linux", "size": len(FAKE_UPDATE), "signature": "00" * 64,
                "sha256": hashlib.sha256(FAKE_UPDATE).hexdigest(), "notes": "",
            },
        }
        if path == "/api/companion/pair/poll":
            Site.polls += 1
            answers[path] = {"status": "paired", "token": "test-token", "handle": "Tester", "sc_handle": "Tester"}
            if Site.polls < 2:
                answers[path] = {"status": "pending"}
        self.send(json.dumps(answers.get(path, {})).encode())

    do_GET = do_POST = answer

    def send(self, body):
        self.send_response(200)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


site = ThreadingHTTPServer(("127.0.0.1", 0), Site)
SITE = f"http://127.0.0.1:{site.server_port}"
threading.Thread(target=site.serve_forever, daemon=True).start()


def asked(path):
    return [request for request in requests if request["path"] == path]


# ---- The stand-in for the desktop: a tray, and messages ----

class Desktop(dbus.service.Object):
    SUPPORTS_MULTIPLE_OBJECT_PATHS = True

    def __init__(self):
        dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
        self.bus = dbus.SessionBus()
        self.names = [dbus.service.BusName(MESSAGES, self.bus)]
        super().__init__(self.bus, "/StatusNotifierWatcher")
        self.add_to_connection(self.bus, "/org/freedesktop/Notifications")
        self.items, self.messages = [], []
        threading.Thread(target=GLib.MainLoop().run, daemon=True).start()

    def show_tray(self):
        self.items.clear()
        self.names.append(dbus.service.BusName(WATCHER, self.bus))

    def hide_tray(self):
        self.bus.release_name(self.names.pop().get_name())
        self.items.clear()

    @dbus.service.method(WATCHER, in_signature="s", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, name, sender=None):
        self.items.append(sender if name.startswith("/") else name)

    @dbus.service.method(PROPERTIES, in_signature="ss", out_signature="v")
    def Get(self, _interface, name):
        return self.GetAll(_interface)[name]

    @dbus.service.method(PROPERTIES, in_signature="s", out_signature="a{sv}")
    def GetAll(self, _interface):
        items = dbus.Array(self.items, signature="s")
        return {"IsStatusNotifierHostRegistered": True, "ProtocolVersion": 0, "RegisteredStatusNotifierItems": items}

    @dbus.service.signal(WATCHER)
    def StatusNotifierHostRegistered(self):
        pass

    @dbus.service.method(MESSAGES, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, _app, _replaces, _icon, title, text, _buttons, _hints, _time):
        self.messages.append(f"{title}: {text}")
        return 1

    def told(self, text):
        return any(text in message for message in self.messages)


class Tray:
    """The app's tray icon, as a desktop sees it."""

    def __init__(self):
        name = wait_for(lambda: desktop.items and desktop.items[-1], "the icon is in the tray")
        # A connection of its own, because the other one is used by the thread that answers the app.
        bus = dbus.bus.BusConnection(os.environ["DBUS_SESSION_BUS_ADDRESS"])
        self.item = bus.get_object(name, "/StatusNotifierItem")
        path = self.item.Get("org.kde.StatusNotifierItem", "Menu", dbus_interface=PROPERTIES)
        self.menu = bus.get_object(name, path)

    def items(self):
        _, (_, _, items) = self.menu.GetLayout(0, -1, dbus.Array([], signature="s"), dbus_interface=MENU)
        return {str(look.get("label", "")).replace("__", "_"): (number, look) for number, look, _ in items}

    def lines(self):
        return list(self.items())

    def choose(self, start):
        found = [number for text, (number, _) in self.items().items() if text.startswith(start)]
        check(found, f"the menu has '{start}'")
        self.menu.Event(found[0], "clicked", dbus.String("", variant_level=1), 0, dbus_interface=MENU,
                        ignore_reply=True)

    def is_on(self, text):
        return self.items()[text][1].get("toggle-state") == 1


# ---- The app, and its window as the browser sees it ----

home = Path(tempfile.mkdtemp(prefix="cml-companion-test-"))
settings = home / ".config/CML Companion/config.json"
installed = home / ".local/bin/cml-companion"
autostart = home / ".config/autostart/cml-companion.desktop"
opened = home / "opened-pages.txt"
runtime = home / "run"
tools = home / "tools"
for folder in runtime, tools, settings.parent:
    folder.mkdir(parents=True, mode=0o700)
(tools / "xdg-open").write_text(f'#!/bin/sh\necho "$1" >> "{opened}"\n')
(tools / "xdg-open").chmod(0o755)
settings.write_text(json.dumps({"site": SITE, "token": None, "sc_handle": None}))
environment = {
    "HOME": str(home), "XDG_RUNTIME_DIR": str(runtime), "PATH": f"{tools}:/usr/bin:/bin", "DISPLAY": ":99",
    "DBUS_SESSION_BUS_ADDRESS": os.environ["DBUS_SESSION_BUS_ADDRESS"],
}


def config():
    return json.loads(settings.read_text())


def start(*arguments, app=None):
    desktop.items.clear()
    return subprocess.Popen([app or installed, *arguments], env=environment)


# Also after a failure, nothing of this may stay behind.
atexit.register(lambda: subprocess.run([APP, "quit"], env=environment, capture_output=True))


def command(*arguments, app=None, **more):
    done = subprocess.run([app or installed, *arguments], env=environment | more, capture_output=True, text=True,
                          stdin=subprocess.DEVNULL, timeout=60)
    return done.returncode, done.stdout + done.stderr


def pages():
    return opened.read_text().split() if opened.exists() else []


class Window:
    """The page that the app opened last."""

    def __init__(self, number_of_pages):
        address = wait_for(lambda: len(pages()) >= number_of_pages and pages()[-1], "the app opens its window")
        self.address, first = address.split("#")
        status, answer = self.ask("/key", first, "")
        check(status == 200, "the key in the address opens it")
        self.key = json.loads(answer)["key"]
        check(self.ask("/key", first, "")[0] == 401, "that key works once")

    def ask(self, path, key=None, body=None, origin=None):
        headers = {"x-cml-key": key or self.key, "origin": origin or self.address.rstrip("/")}
        request = urllib.request.Request(self.address.rstrip("/") + path, None if body is None else body.encode(), headers,
                                         method="GET" if body is None else "POST")
        try:
            with urllib.request.urlopen(request, timeout=5) as answer:
                return answer.status, (answer.readline() if path == "/view" else answer.read()).decode()
        except urllib.error.HTTPError as error:
            return error.code, ""

    def view(self):
        return json.loads(self.ask("/view")[1])

    def panel(self, kind):
        panel = self.view()["panel"]
        return panel if panel and panel["kind"] == kind else None

    def do(self, path, body=""):
        check(self.ask(path, body=body)[0] == 200, f"the window takes {path}")


def saved_passphrase():
    """What the keyring holds, read with another program."""
    done = subprocess.run(["secret-tool", "lookup", "application", "cml-companion", "type", "telemetry-passphrase"],
                          capture_output=True, text=True)
    return done.stdout.strip()


def everything_in(folder):
    return b"".join(path.read_bytes() for path in folder.rglob("*") if path.is_file())


desktop = Desktop()
desktop.show_tray()
keyring = subprocess.run(["gnome-keyring-daemon", "--unlock", "--components=secrets"], input="a password", text=True,
                         env=environment, capture_output=True)
check(keyring.returncode == 0, "the keyring runs")

print("\nCommands")
code, text = command("help", app=APP)
check(code == 0 and "cml-companion install" in text, "help")
code, text = command("status", app=APP)
check(code == 0 and "Paired:     no" in text, "status, not paired")
code, text = command("nonsense", app=APP)
check(code != 0 and "Unknown command" in text, "an unknown command is an error")
check(command("run", app=APP)[0] != 0, "run refuses before pairing")
code, text = command(app=APP, DISPLAY="")
check(code == 0 and "cml-companion pair" in text, "without a desktop it shows the help")

print("\nInstall")
code, text = command("install", app=APP)
check(code == 0, "it installs without questions")
check(installed.read_bytes() == APP.read_bytes(), "the installed app is the one that was built")
entry = home / ".local/share/applications/cml-companion.desktop"
check(f"Exec={installed}\n" in entry.read_text(), "it is in the list of apps")
check((home / ".local/share/icons/hicolor/scalable/apps/cml-companion.svg").exists(), "with an icon")
check(f"Exec={installed} tray --background\n" in autostart.read_text(), "it starts at sign-in")
for file in entry, autostart:
    problems = subprocess.run(["desktop-file-validate", file], capture_output=True, text=True).stdout
    check(not problems, f"{file.parent.name}/{file.name} is a correct entry")

print("\nPairing")
window = Window(1)
check(window.panel("pair"), "it asks to pair")
wait_for(lambda: (window.panel("pair") or {}).get("code") == "ABCD  2345", "it shows the code")
check(window.ask("/view", key="0" * 64)[0] == 401, "nobody can read it without the key")
check(window.ask("/do", body='"quit"', origin="https://example.com")[0] == 401, "another website can't use it")
wait_for(lambda: window.panel("pair").get("paired") == "Tester", "it says that this PC is paired")
check(config()["token"] == "test-token", "the token is saved")
check(settings.stat().st_mode & 0o777 == 0o600, "only this account can read the settings")
sent = json.loads(asked("/api/companion/pair/start")[0]["body"])
check(sorted(sent) == ["app_version", "device_name"], "pairing sends only the PC name and the app version")
check(sent["device_name"] == os.uname().nodename, "the PC has its own name")

print("\nPassphrase")
window.do("/yes")
wait_for(lambda: window.panel("passphrase"), "it asks for the passphrase")
window.do("/passphrase", " ")
wait_for(lambda: "Paste the passphrase" in window.panel("passphrase")["problem"], "an empty passphrase is refused")
window.do("/passphrase", PASSPHRASE)
wait_for(lambda: saved_passphrase() == PASSPHRASE, "the keyring has it")
check(PASSPHRASE.encode() not in everything_in(home), "no file has it as plain text")
wait_for(lambda: asked("/api/companion/config"), "the session reads the settings")

print("\nTray")
tray = Tray()
check("Waiting for game" in tray.lines(), "the menu shows the status")
tray.choose("Pause sharing")
wait_for(lambda: config()["paused"], "Pause sharing is remembered")
wait_for(lambda: "Resume sharing" in tray.lines(), "the menu offers to resume")
check([item["text"] for item in window.view()["items"] if item] == [line for line in tray.lines() if line],
      "the window has the same choices")
check("Add to my apps" not in tray.lines(), "it knows that it is installed")
check(tray.is_on("Start when I sign in"), "Start when I sign in is on")
tray.choose("Start when I sign in")
wait_for(lambda: not autostart.exists(), "it can be turned off")
window.do("/do", '"toggle_autostart"')
wait_for(lambda: tray.is_on("Start when I sign in"), "the window turns it on again")
icon = tray.item.Get("org.kde.StatusNotifierItem", "IconPixmap", dbus_interface=PROPERTIES)
check([(width, len(data)) for width, _, data in icon][0] == (22, 22 * 22 * 4), "the icon has a picture")
before = len(pages())
check(start().wait(10) == 0, "a second start ends at once")
old, window = window, Window(before + 1)
check(old.ask("/view")[0] == 401, "the window before it doesn't work any more")

print("\nEdge screen")


def listens():
    """How many doors the app has open on this PC."""
    own = {os.readlink(link) for link in Path(f"/proc/{app_process()}/fd").iterdir() if link.is_symlink()}
    tables = [path for path in map(Path, ("/proc/net/tcp", "/proc/net/tcp6")) if path.exists()]
    lines = [line.split() for table in tables for line in table.read_text().splitlines()[1:]]
    return sum(line[3] == "0A" and f"socket:[{line[9]}]" in own for line in lines)


def app_process():
    return subprocess.run(["pgrep", "-f", f"^{installed}"], capture_output=True, text=True).stdout.split()[0]


edge = WAYS["/api/companion/edge"]
doors = listens()
check(not asked("/api/companion/edge"), "there is no connection for it before it is turned on")
tray.choose("Edge screen through cml.tools")
window = Window(before + 2)
question = wait_for(lambda: window.panel("question"), "it asks first")
check("Edge screen" in question["text"] and "your health" in question["text"], "it says what the page shows")
check(not config().get("edge_key") and not asked("/api/companion/edge"), "it is off until then")
window.do("/yes")
link = wait_for(lambda: (window.panel("edge") or {}).get("link"), "it shows the link")
page, key = link.split("#")
check(page == f"{SITE}/edge" and len(key) == 64, "the link has a long key")
check(config()["edge_key"] == key, "it is remembered")
check(not edge.open and not edge.lines, "nothing goes out while sharing is paused")
tray.choose("Resume sharing")
wait_for(lambda: edge.lines, "a reading goes to the page")
opened_with = asked("/api/companion/edge")[-1]
room = json.loads(opened_with["body"])["room"]
check(opened_with["auth"] == "Bearer test-token" and len(room) == 32, "the connection is opened with the token of this PC")
check(key not in json.dumps(requests) and room not in key, "the site never gets the key")
check(all(len(base64.b64decode(line, validate=True)) > 28 for line in edge.lines), "the readings are locked")
check(listens() == doors, "the app opens no door on this PC for it")
tray.choose("Edge screen through cml.tools")
wait_for(lambda: not edge.open, "turning it off closes the connection")
check(not config().get("edge_key"), "the old link is of no use then")
tray.choose("Pause sharing")
wait_for(lambda: config()["paused"], "sharing is paused again")

print("\nA fake update")
wait_for(lambda: asked("/api/companion/download"), "the app downloads it", 40)
check(asked("/api/companion/latest")[-1]["query"] == "system=linux", "it asks for a Linux version")
wait_for(lambda: desktop.told("not signed with the CML key"), "it says why it isn't used")
check(installed.read_bytes() == APP.read_bytes() and not installed.with_name("cml-companion.new").exists(),
      "it is not used and not kept")

print("\nRestart")
check(command("quit")[0] == 0, "quit says that it worked")
wait_for(lambda: desktop.bus.get_name_owner(WATCHER) and not (runtime / "cml-companion.sock").exists(), "it is gone")
before = len(pages())
settings.write_text(json.dumps(config() | {"edge_page": True, "edge_key": key}))  # as an older version leaves it
app = start("tray", "--background")
tray = Tray()
wait_for(lambda: "Waiting for game" in tray.lines(), "it uses the saved passphrase")
check("Sharing paused on this PC" in tray.lines(), "it is still paused")
wait_for(lambda: desktop.told("off until you say yes"), "after an update it says that the Edge screen is off")
check(not tray.is_on("Edge screen through cml.tools") and not edge.open, "and it is")
check("edge_page" not in config(), "it says so once")
check(len(pages()) == before, "at sign-in no window opens")
check("running already" in command("run", "--mock", "Tester")[1] or "paused" in command("run")[1],
      "the run command respects the pause")
tray.choose("Resume sharing")
wait_for(lambda: not config()["paused"], "Resume sharing is remembered")
code, text = command("run", "--mock", "Tester")
check(code != 0 and "running already" in text, "the run command waits for its turn")
tray.choose("Quit")
check(app.wait(10) == 0, "Quit in the menu ends it")

print("\nA desktop without a tray")
desktop.hide_tray()
app = start()
window = Window(before + 1)
check(not window.view()["tray"], "it knows that there is no tray")
desktop.show_tray()
Tray()
wait_for(lambda: window.view()["tray"], "the icon comes up when the desktop gets one")
window.do("/do", '"quit"')
check(app.wait(10) == 0, "Quit in the window ends it")

print("\nA test flight")
code, text = command("run", "--mock", "Tester")
check(code == 0 and "Test flight finished" in text, "it runs to the end")
uploads = asked("/api/companion/ingest")
check(uploads and all(upload["auth"] == "Bearer test-token" for upload in uploads),
      f"{len(uploads)} uploads, each with the token of this PC")
bodies = "".join(upload["body"] for upload in uploads).lower()
check(not any(word in bodies for word in ("uec", "crime", "orison")), "without aUEC, CrimeStat or location")

live = WAYS["/api/companion/live"]
first = json.loads(live.lines[0])
check(first["player_name"] == "Tester" and "all" in first, "the readings in real time start with a whole one")
check(any("changed" in json.loads(line) for line in live.lines), f"then only what changed: {len(live.lines)} readings")
bodies = "".join(live.lines).lower()
check(not any(word in bodies for word in ("uec", "crime", "orison")), "also without aUEC, CrimeStat or location")

print("\nUnpair and remove")
app = start("tray", "--background")
Tray()
code, _ = command("unpair")
check(code == 0 and app.wait(10) == 0, "unpair closes the running copy, which has the token in memory")
check(not config()["token"] and not config().get("edge_key") and not saved_passphrase(), "it deletes the secrets")
check(command("uninstall")[0] == 0, "it can be removed")
left = [path for path in home.rglob("*") if "cml" in path.name.lower() and path.is_file()]
check(left == [runtime / "cml-companion.lock"], "only the settings are left")
check(command("uninstall", "--settings", app=APP)[0] == 0 and not settings.parent.exists(), "and they can go too")
print("\nAll good.")
