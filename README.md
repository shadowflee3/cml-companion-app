# CML Companion

[![Build](https://github.com/shadowflee3/cml-companion-app/actions/workflows/build.yml/badge.svg)](https://github.com/shadowflee3/cml-companion-app/actions/workflows/build.yml)

CML Companion is a small Windows app for members of CML, a Star Citizen org. It reads the game data that Star Citizen
offers on your own PC and, if you say yes, sends it to [cml.tools](https://cml.tools). The org uses it during ops to see
who is flying what, whose ship is damaged and who needs a rescue.

The code is here so that you, or someone you trust, can check what the app does before you run it.

This project is unofficial and independent. It is neither endorsed nor supported by Roberts Space Industries or Cloud
Imperium Games.

## Set it up

1. Get `CML-Companion-Setup-<version>.exe` from [Releases](https://github.com/shadowflee3/cml-companion-app/releases)
   and run it. It installs for your Windows account only and needs no admin rights.
2. In Star Citizen, open **Options > Comms, FOIP, VR & Head Tracking** and turn on **Game Telemetry**.
3. The app shows a code. Open [cml.tools/pair](https://cml.tools/pair), sign in with Discord, read what is shared, and
   type the code.
4. Copy **Game Telemetry Passphrase** from the same options page into the app. The game makes this password so that only
   the apps you choose can read its data. The app never sends it anywhere but to the game.

The app then sits in the tray, next to the clock. Right-click its icon for everything else.

## What it reads on your PC

- **Star Citizen's Game Telemetry.** This is an official feature that you turn on in the game's options. The app
  connects to it at `127.0.0.1`, which means "this PC only".
- **`Game.log`**, a text file the game writes, and the older logs next to it. The app checks where they are, but only
  opens them if you turn on blueprint import or the kill feed.
- **Your PC's name**, so you can tell your PCs apart on your profile.
- **Its own settings**, in `%APPDATA%\CML Companion`.

It doesn't read the game's memory or ask for your RSI password. It never does anything in the game by itself. The only
way it can press something is a button that you touch on the Edge screen, described below. That is off until you turn it
on.

## What it sends, and when

Everything goes to `https://cml.tools`, unless you choose another site yourself with `cml-companion pair --site`.
[PRIVACY.md](PRIVACY.md) lists it all, and [docs/telemetry-fields.txt](docs/telemetry-fields.txt) goes through the
game's data field by field.

| What | When |
|---|---|
| A pairing request with your PC's name and the app version | When the pairing window opens. It opens by itself if you start the app before you have paired |
| A request for your sharing settings, with this PC's token (a key that lets this PC send data as you) | Every 20 to 60 seconds, once you are paired and have entered the passphrase. Also while paused |
| Your in-game handle, ship, seat, hull, shields, fuel, weapons, flight data, and whether you are alive, downed or dead. With the game's own "Debug Info" option on, also frame rate and ping | Only while sharing is on |
| Where you are, your contract, and your game server | Only if you also tick location |
| Health, oxygen and other body readings | Only if you also tick health |
| Blueprint names from `Game.log` | Only if you turn on blueprint import |
| Who killed whom, with the weapon, from `Game.log`. This includes other players' names | Only while sharing is on, and only if you also turn on the kill feed |
| A request for the address of the Edge screen, with this PC's token | Only if you turn on the Edge screen: when its page opens, and when that address stops working |
| A check for a new app version | 20 seconds after the app starts, then every 6 hours. Every 5 minutes after a failed check, or while an update waits |

Your aUEC balance and CrimeStat never leave your PC. Neither does the game's telemetry passphrase.

Sharing can be "only during ops" or "whenever I play". You choose on cml.tools.

**Before you agree:** CIG's [developer terms](licenses/STAR-CITIZEN-DEVELOPER-TERMS.txt), section 5, tell apps to keep
telemetry on the player's own PC unless CIG's documentation allows a transfer, and not to pool it across players. An org
board like this one does pool it. CIG could object to that. The pairing page on cml.tools tells you about this risk
before you tick the box.

## The Edge screen: buttons for your own ship

Version 0.6.0 and newer can show a page on a small touch screen next to your monitor, such as a Corsair Xeneon Edge. It
shows your org's op, live readings of your own ship, and buttons for that ship: landing gear, lights, doors, power,
quantum jump and so on.

1. Right-click the tray icon and tick **Edge screen on this PC**. The app copies a link.
2. In iCUE, add a widget that shows a web page to your screen, and paste the link. A browser on the same PC works too.
3. For the buttons, set **Game Telemetry Actions** to **Yes** in Star Citizen, on the page with the other telemetry
   options. It is off by default.

What to know about it:

- **It only works on this PC.** The app serves the page on `127.0.0.1`, which other devices can't reach. The link has a
  key in it, so another website that is open on your PC can't use it either.
- **One touch is one action.** Nothing is pressed by itself, on a timer, or because of what happens in the game. CIG's
  terms ask for that too.
- **Nobody else can fly your ship.** Presses go from the page to this app to your game. They never go through cml.tools.
- **Some actions are left out on purpose:** self destruct, eject, emergency exit and jettison. `src/edge/actions.rs` has
  the list of what may be pressed.
- **Power can be switched on and off, not moved.** The game has no action yet that moves power between weapons, engines
  and shields.
- **The page itself comes from cml.tools**, inside a frame. The app gives it your ship's readings for as long as it is
  open, also while sharing is paused. The page shows them and doesn't send them on. [PRIVACY.md](PRIVACY.md) says more.

Untick **Edge screen on this PC** to close it. The page then stops at once.

## How to stop it

- **For now:** right-click the tray icon and choose **Pause sharing**. It stays paused after a restart, and nothing from
  the paused time is sent later. (Blueprint import has its own switch and goes on when you resume.)
- **For good:** choose **Unpair this PC** in the same menu. This deletes the token and the saved passphrase from your
  PC. Then remove the PC on **My profile** too, so that the token stops working on the site.
- **On the site:** **My profile** on cml.tools can turn sharing off, remove a PC, and delete all your telemetry. The app
  notices a change within about a minute. If it can't read your settings for 90 seconds, it stops sending until it can.
- **Remove the app:** use Windows **Settings > Apps**. The uninstaller asks if your settings should go too. If you only
  have the `.exe`: untick **Start with Windows**, choose **Unpair this PC** and then **Quit**, and delete the `.exe` and
  the folder `%APPDATA%\CML Companion`.

## What it costs your PC

Very little. These are measurements of 0.5.2 on one of GitHub's Windows machines, with a stand-in for the game that
sends 20 full frames a second, as Star Citizen does. A gaming PC is faster than that machine.

| | Processor | Memory | Sent |
|---|---|---|---|
| No game running | none that could be measured | 12 MB | a settings check every 20 to 60 seconds |
| Playing, everything shared | 0.5% of one core | 14 MB | about 7 KB every 10 to 20 seconds |
| Playing, sharing paused | 0.4% of one core | 13 MB | the settings check |

- With blueprint import on, the app reads your old game logs once after it starts. That is the only time it uses the
  disk much. It does so at the lowest priority, so the game goes first.
- The threads that read and send data also have a lower priority than the game.
- Turning on **Game Telemetry** makes Star Citizen itself do some work. This can't be measured without the game. To see
  it on your PC, note your frame rate in the same place three times: with Game Telemetry off, with it on, and with it on
  and this app running.

## Updates

The app installs its own updates while it isn't connected to Star Citizen. An update must come from the site you paired
with and carry a signature made with CML's private key. That key isn't on the website and isn't in this repository.

To decide for yourself, right-click the tray icon and untick **Install updates automatically**. The app then only tells
you when there is a new version.

## Check that your download matches this code

**Version 0.5.1 and older** were built before this repository existed, from slightly older code. They can't be matched
to it.

**From version 0.5.2**, the build gives the same file every time, so anyone can compare:

1. On your PC, open PowerShell and get the fingerprint (SHA-256) of the app you have:

   ```
   Get-FileHash "$env:LOCALAPPDATA\Programs\CML Companion\cml-companion.exe"
   ```

2. Compare it with `SHA256SUMS.txt` under that version in
   [Releases](https://github.com/shadowflee3/cml-companion-app/releases). Capital and small letters don't matter.
3. That only shows that you have the released file. To see that the released file was made from this code, build that
   version yourself, as described below. Or look under **Actions**, where GitHub built it and printed the same
   fingerprints: in the **Build** run of 0.5.2, and in the **Publish release** run of every version after it.

The match needs the same tools: Ubuntu 24.04 with its `mingw-w64`, `protobuf-compiler` and `nsis` packages. If Ubuntu
updates those, the fingerprint can change even though the code didn't.

Windows may say that the publisher is unknown. The app doesn't have a paid Microsoft code-signing certificate.

### How a version is published

This is how it works after 0.5.2:

1. A new version is prepared in the open, in a folder `releases/<version>`. It holds the notes, the expected
   fingerprints and the signature. The signature is made elsewhere, because the signing key isn't on GitHub.
2. A maintainer starts **Publish release** under **Actions** by hand. Nothing else starts it.
3. GitHub builds the app from this code. It only publishes if that build has the expected fingerprints, the signature
   fits this file and this version, the changelog has the version and its date, and the version isn't out yet
   (`scripts/check-release.sh`).

An installed app doesn't update from GitHub. It gets the version once CML also puts it on cml.tools.

## Build it yourself

On Ubuntu 24.04, with [rustup](https://rustup.rs) installed:

```
sudo apt-get install protobuf-compiler gcc-mingw-w64-x86-64 nsis
scripts/build-windows.sh
```

The app and the setup file are then in `dist/`. The build works in `/tmp/cml-companion-build`, and empties that folder
and `dist/` first. It downloads CIG's Star Citizen SDK from [their GitHub](https://github.com/cig-oss/starcitizen-sdk).
No SDK code is copied into this repository.

An app you built yourself also installs CML's official updates. Turn automatic updates off to keep your own build.

## Check the code

Start with these:

| File | What it does |
|---|---|
| `src/settings.rs` | `may_send` says whether your settings on the site allow telemetry |
| `src/session/mod.rs` | The main loop. `may_send` adds the pause. `upload` is the only function that sends telemetry |
| `src/privacy.rs` | Takes private fields out of the game's data |
| `src/tracker.rs`, `src/snapshot.rs` | Turn the game's data into events and a status |
| `src/gamelog.rs`, `src/kills.rs`, `src/blueprints.rs` | Read blueprint and death lines from `Game.log` |
| `src/site.rs`, `src/pairing.rs` | Every request to the site, apart from updates |
| `src/update.rs`, `src/tray/updates.rs` | Check and install updates |
| `src/address.rs` | Which addresses the app may talk to |
| `src/secret.rs`, `src/config.rs` | What is saved on your PC |
| `src/priority.rs` | Lets the game and other programs go first |
| `src/edge/mod.rs` | The Edge screen. `Stage::press` is the only function that presses something in the game |
| `src/edge/actions.rs` | What may be pressed |
| `src/edge/http.rs` | The small web server for that page, and who may use it |
| `src/edge/page.js` | Runs in the page. Passes readings to it, and touches back |
| `src/tray/` | The tray icon, its menu and the two windows |

To see what the app would send, without the game and without sending it:

```
cargo run -- mock-payloads
```

That prints the telemetry of a scripted test flight, with location and health on. It doesn't show the kill feed or the
blueprint import: for those, see `event` in `src/kills.rs` and `add_blueprints` in `src/site.rs`.

`scripts/check.sh` runs the formatting check, the lints, the tests, a check of the licence list and a test of the script
that checks a release. GitHub does the same after every change. It also sets the finished app up on Windows and uses it
against a stand-in for cml.tools (`scripts/test-on-windows.ps1`), and measures what it costs
(`scripts/measure-on-windows.ps1`).

The tests use a stand-in for the game too. Star Citizen itself can't run there, so how the app works with the real game
is only tested by hand.

## Questions and problems

Open an [issue](https://github.com/shadowflee3/cml-companion-app/issues) for a bug, or for any question about the code
or your data. Issues are public, so leave out anything personal. For a private question, use the contact at the end of
[cml.tools/legal](https://cml.tools/legal). For a security problem, see [SECURITY.md](SECURITY.md) and please don't post
it publicly.

## Licence

The code in this repository is under the [MIT licence](LICENSE). CIG's SDK, which the app is built with, has its own
licence: the [Star Citizen Developer Terms](licenses/STAR-CITIZEN-DEVELOPER-TERMS.txt). It allows free, non-commercial
Star Citizen projects only, so that limit also covers the built app. Other packages are listed in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
