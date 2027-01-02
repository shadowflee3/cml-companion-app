# CML Companion


[![Build](https://github.com/shadowflee3/cml-companion-app/actions/workflows/build.yml/badge.svg)](https://github.com/shadowflee3/cml-companion-app/actions/workflows/build.yml)

CML Companion is a small app for members of CML, a Star Citizen org. It runs on Windows and Linux. It reads the game
data that Star Citizen offers on your own PC and, if you say yes, sends it to [cml.tools](https://cml.tools). The org
uses it during ops to see who is flying what, whose ship is damaged and who needs a rescue.

The code is here so that you, or someone you trust, can check what the app does before you run it.

This project is unofficial and independent. It is neither endorsed nor supported by Roberts Space Industries or Cloud
Imperium Games.

## Set it up

1. Get the app from [Releases](https://github.com/shadowflee3/cml-companion-app/releases). It installs for your account
   only and needs no admin rights.
   - **Windows:** run `CML-Companion-Setup-<version>.exe`.
   - **Linux:** unpack `CML-Companion-<version>-linux-x86_64.tar.gz`, open a terminal in the new folder and run
     `./cml-companion install`.
2. In Star Citizen, open **Options > Comms, FOIP, VR & Head Tracking** and turn on **Game Telemetry**.
3. The app shows a code. Open [cml.tools/pair](https://cml.tools/pair), sign in with Discord, read what is shared, and
   type the code.
4. Copy **Game Telemetry Passphrase** from the same options page into the app. The game makes this password so that only
   the apps you choose can read its data. The app never sends it anywhere but to the game.

The app then sits in the tray, next to the clock. Right-click its icon for everything else. If your Linux desktop has no
tray, see [below](#on-linux).

## What it reads on your PC

- **Star Citizen's Game Telemetry.** This is an official feature that you turn on in the game's options. The app
  connects to it at `127.0.0.1`, which means "this PC only".
- **`Game.log`**, a text file the game writes, and the older logs next to it. The app checks where they are, but only
  opens them if you turn on blueprint import, the kill feed or the check of your party.
- **Your PC's name**, so you can tell your PCs apart on your profile.
- **Its own settings**, in `%APPDATA%\CML Companion` on Windows and `~/.config/CML Companion` on Linux.
- **On Linux, also the list of your running programs and the folders where game launchers keep Star Citizen.** That is
  how it finds `Game.log`. Nothing of this is sent. `src/prefixes.rs` has the list of folders.

- **The clipboard, for one moment:** only after you tap **Send my spot** or **Check where I am** on the Edge screen, for
  the position that the game puts there.

It doesn't read the game's memory or ask for your RSI password. It never does anything in the game by itself. The only
way it can press something is a button that you touch on the Edge screen, described below. That is off until you turn it
on.

## What it sends, and when

Everything goes to `https://cml.tools`, unless you choose another site yourself with `cml-companion pair --site`.
This table lists it all. [docs/telemetry-fields.txt](docs/telemetry-fields.txt) goes through the game's data field by
field, and [PRIVACY.md](PRIVACY.md) is the app's privacy page.

| What | When |
|---|---|
| A pairing request with your PC's name and the app version | When the pairing window opens. It opens by itself if you start the app before you have paired |
| A request for your sharing settings, with this PC's token (a key that lets this PC send data as you) | Every 20 to 60 seconds, once you are paired and have entered the passphrase. Also while paused |
| Your in-game handle, ship, seat, hull, shields, fuel, weapons, flight data, and whether you are alive, downed or dead. With the game's own "Debug Info" option on, also frame rate and ping | Only while sharing is on: every 5 seconds. In real time while somebody has your readings open, see below |
| Where you are, your contract, and your game server | Only if you also tick location |
| Health, oxygen and other body readings | Only if you also tick health |
| Your CrimeStat | Only if you also switch on CrimeStat |
| Blueprint names from `Game.log` | Only if you turn on blueprint import |
| Who is in your party during an op, by name and the game's number, from `Game.log`. This includes other players' names | Only if you turn on "Check my party during ops", from an hour before an op until it ends |
| Who killed whom, with the weapon, from `Game.log`. This includes other players' names | Only while sharing is on, and only if you also turn on the kill feed |
| Everything that the game tells the app, locked so that the site can't read it, for your own Edge screen | Only if you turn on the Edge screen: up to four times a second while its page is open |
| A request for your org's op, ships and people, for the Edge screen | Only if you turn on the Edge screen: every 5 to 15 seconds while its page is open |
| "I'm on it" for a member who needs help, or that you can't make it | Only when you touch that button on the Edge screen |
| A danger report: the kind, the place, where you are jumping to, and your game server | Only when you touch **Report danger** on the Edge screen |
| Your exact position, with the place, your ship and your game server | Only when you touch **Send my spot** on the Edge screen |
| A check for a new app version | 20 seconds after the app starts, then every 6 hours. Every 5 minutes after a failed check, or while an update waits |

The game's telemetry passphrase never leaves your PC. Your aUEC balance only does as a part of the locked readings for
your own Edge screen.

**In real time:** while you have your own readings open on cml.tools, the app sends up to 20 a second, which is every
reading that the game makes. When only others look, who may see your telemetry on the site, it sends five a second.
While nobody looks, it sends none of these. The same choices count for them as for the readings every 5 seconds: what
you don't share isn't in them. `src/live/` is all of it. cml.tools passes them on and doesn't store them.

**The check of your party** is for CML's op leads, who want to know when somebody they don't trust joins an op. It is off
until you turn on "Check my party during ops" on your profile page on cml.tools. Then, from an hour before an op until it
ends, the app reads in `Game.log` who is in your party. Each time that changes, it sends the list: for each person the
number that the game has for them, and their name if the log has it. It sends nothing else about them, such as where they
are or what they do, and your own name isn't in the list. cml.tools compares the list with the leads' blacklist and looks
up which organizations those players show on their public RSI page. If something fits, the leads get a warning on the
site, in their Discord channel and from their own app, and see that it came from your app. cml.tools writes nothing
down about the others. It works with telemetry sharing off too. **Pause sharing** stops it. `src/party.rs` is all of it.

Sharing can be "only during ops" or "whenever I play". You choose on cml.tools.

**Before you agree:** CIG's [developer terms](licenses/STAR-CITIZEN-DEVELOPER-TERMS.txt), section 5, tell apps to keep
telemetry on the player's own PC unless CIG's documentation allows a transfer, and not to pool it across players. An org
board like this one does pool it. CIG could object to that. The pairing page on cml.tools tells you about this risk
before you tick the box.

## On Linux

Star Citizen has no Linux version. Players run the Windows version with Wine or Proton, for example with the
[LUG Helper](https://github.com/starcitizen-lug/lug-helper). This app is a native Linux program next to it. Wine shares
the PC's own network, so the app reaches the game's telemetry at `127.0.0.1`, as on Windows.

**What has been tried:** the app with a stand-in for the game that runs under Wine, its tray icon on KDE Plasma 5,
GNOME 46 and Xfce, and saving the passphrase in GNOME Keyring and KWallet. **What hasn't:** the real game, a real Steam
Deck, and Plasma 6. Please open an [issue](https://github.com/shadowflee3/cml-companion-app/issues) if something
doesn't work for you.

- **It is one file without dependencies**, for any distribution on a 64-bit Intel or AMD PC. It goes to
  `~/.local/bin/cml-companion`, so it also works where the system can't be changed, as on SteamOS.
- **No tray?** GNOME only has one with the
  [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/). Without it, open **CML
  Companion** from your list of apps. Its page has everything that the tray menu has.
- **The windows of the app are pages in your browser.** The app itself serves them, to this PC only.
- **The passphrase is saved in your desktop's keyring**, such as GNOME Keyring or KWallet. If there is none, the app
  asks for the passphrase each time it starts. It never writes it to a file. If KDE asks you to create a wallet, pick
  **Classic**, unless you already use GPG.
- **On a Steam Deck** it runs in desktop mode. Game mode has no tray and doesn't start other programs at sign-in.
- **The game's log isn't found?** Choose the folder yourself: `cml-companion blueprints --folder <your LIVE folder>`.
- `cml-companion help` lists what it can do without a desktop.

## The Edge screen: your ship on a second screen

You can have a page of your own on a small touch screen next to your monitor, such as a Corsair Xeneon Edge. It shows
everything that the game tells the app, four times a second: your ship with its shields and systems, the numbers of your
flight, your body, your contract, and whether lag comes from your PC or from the server. It has buttons for your ship:
landing gear, lights, doors, power, quantum jump and so on. It has a star map with routes. And it shows your org's op
and who needs help.

1. Right-click the tray icon and tick **Edge screen through cml.tools**. The app says what the page shows and asks if
   you want it. After your yes it copies your link. (On Linux it shows the link.)
2. In iCUE, add a **URL** widget to your screen and paste the link. It also works in a browser, on this PC or on a
   tablet.
3. For the buttons, set **Game Telemetry Actions** to **Yes** in Star Citizen, on the page with the other telemetry
   options. It is off by default.

What to know about it:

- **It is off until you tick it.** Until then there is no connection for it and no reading is prepared. If you used the
  Edge screen of version 0.7.0, tick it again after the update. The link is a new one.
- **It goes through cml.tools, locked.** iCUE only shows pages from the internet with https. So the page comes from
  cml.tools, and the app sends your readings there for it. Before a reading leaves this PC, the app locks it with a key
  that is only in your link, after the `#`. A browser never sends that part of a link to a site. The site passes the
  locked lines on, can't read them, and doesn't store them. `src/edge/seal.rs` is the lock, and `src/edge/page/relay.js`
  the other side of it.
- **What you still trust the site with:** the page itself comes from cml.tools. It is meant to be the page in
  `src/edge/page/`, and your browser can show you what it got. But a site that was changed on purpose could send
  another page, and that one could read your link. If you don't want that, leave the Edge screen off.
- **The app opens no door on your PC for it.** It makes one connection to cml.tools and hears there if a screen is open
  and what you touched. It sends readings only while a screen is open.
- **Keep the link to yourself.** Whoever has it can see your readings and press your buttons. If somebody else got it,
  untick the Edge screen and tick it again: the new link has a new key, and the old one doesn't work any more.
- **It shows things that you may not share**, such as your health, your place and your money. Nobody without your link gets
  them through this page.
- **Nothing old can be used again.** The site can't make up a touch, because it doesn't have the key. The app takes
  each one once, and only within a few seconds after a reading.
- **One touch is one action.** Nothing is pressed by itself, on a timer, or because of what happens in the game. CIG's
  terms ask for that too.
- **Send my spot and Check where I am** type one command into the game's chat, on Windows only: `/showlocation`. The app
  brings the game to the front and presses Enter, Ctrl+V and Enter. It checks before each key that the game is in front,
  waits until you hold no key, and does nothing while a menu of the game is open. The game then copies your position to
  the clipboard, in place of what was there. The first time, the page explains this before anything happens. You can
  also type the command yourself and paste the answer into the page. `src/chat/typing.rs` is all of it.
- **The way to someone** is worked out on this PC from their position and yours. On a planet or moon it is a direction,
  a distance along the ground and how much higher or lower they are. In open space it is only a distance, in a straight
  line. The sizes and the turning of the planets are measured by players, so expect it to be off by a few hundred
  metres.
- **Nobody without your link can fly your ship.** Presses go through cml.tools locked, as the readings do.
- **Some actions are left out on purpose:** self destruct, eject, emergency exit and jettison. `src/edge/actions.rs` has
  the list of what may be pressed.
- **Power can be switched on and off, not moved.** The game has no action yet that moves power between weapons, engines
  and shields.
- **The map doesn't fly for you.** The game takes no destination from an app. So the map says which place to pick next
  in the game's star map, shows the two buttons you need, and goes on when the game says that you arrived.
- **The times on the map are worked out** from your ship's quantum drive and the distance. They fitted real jumps within
  about 3%. Getting ready before a jump is an estimate, and the trip through a jump point isn't counted. If you changed
  the drive, the map notices it on a long jump, or you pick it yourself.
- **Avoid pirates can't promise that.** That way stops at a quiet place first, so that you don't come in on the straight
  lines that most ships take and where traps wait. Around danger goes round what members reported in the last hour.
- **The see-through ship is a fan-made drawing**, by [Sokren](https://github.com/Sokren/sc-telemetry-deck), who drew the
  ships by hand from pictures of them. No file of the game is in it, and the designs of the ships belong to Cloud
  Imperium. The engines and guns are part of the drawing. Where the other systems sit inside is our estimate.
- **About 40 vehicles and ships have no such drawing yet.** They get a simpler one of our own, made from facts: size,
  engines, guns and parts. It isn't the ship's real shape.
- **RSI's own models:** if you have the official [Fan Kit](https://robertsspaceindustries.com/en/fankit), you can load
  the ship models from it. They stay in your browser.

Untick **Edge screen through cml.tools** to close it. Every open page then stops at once. **Pause sharing** stops it
too, until you resume.

## How to stop it

- **For now:** right-click the tray icon and choose **Pause sharing**. It stays paused after a restart, and nothing from
  the paused time is sent later. (Blueprint import has its own switch and goes on when you resume.)
- **For good:** choose **Unpair this PC** in the same menu. This deletes the token and the saved passphrase from your
  PC. Then remove the PC on **My profile** too, so that the token stops working on the site.
- **On the site:** **My profile** on cml.tools can turn sharing off, remove a PC, and delete all your telemetry. The app
  notices a change within about a minute. If it can't read your settings for 90 seconds, it stops sending until it can.
- **Remove the app from Windows:** use **Settings > Apps**. The uninstaller asks if your settings should go too. If you
  only have the `.exe`: untick **Start with Windows**, choose **Unpair this PC** and then **Quit**, and delete the
  `.exe` and the folder `%APPDATA%\CML Companion`.
- **Remove the app from Linux:** run `~/.local/bin/cml-companion uninstall --settings`. Without `--settings`, it keeps
  your settings and the saved passphrase.

## What it costs your PC

Very little. The table has measurements of 0.5.2 on one of GitHub's Windows machines, with a stand-in for the game that
sends 20 full frames a second, as Star Citizen does. A gaming PC is faster than that machine. Version 0.5.2 sent a
reading every 10 to 20 seconds. Since 0.8.0 it is every 5 seconds.

| | Processor | Memory | Sent |
|---|---|---|---|
| No game running | none that could be measured | 12 MB | a settings check every 20 to 60 seconds |
| Playing, everything shared | 0.5% of one core | 14 MB | about 7 KB every 10 to 20 seconds |
| Playing, sharing paused | 0.4% of one core | 13 MB | the settings check |

- With blueprint import on, the app reads your old game logs once after it starts. That is the only time it uses the
  disk much. It does so at the lowest priority, so the game goes first.
- The threads that read and send data also have a lower priority than the game.
- Version 0.8.0 was measured on a Linux server with the same stand-in: about 1% of one core while nobody looks, 3% while
  it sends 20 readings a second, and about 50 KB a second of upload then, in a flight where every number changes all the
  time. An open Edge screen takes about 1% as well. The browser that shows the page needs some too. While the Edge
  screen is off, it costs nothing.
- Turning on **Game Telemetry** makes Star Citizen itself do some work. This can't be measured without the game. To see
  it on your PC, note your frame rate in the same place three times: with Game Telemetry off, with it on, and with it on
  and this app running.

## Updates

The app installs its own updates while it isn't connected to Star Citizen. An update must come from the site you paired
with and carry a signature made with CML's private key. That key isn't on the website and isn't in this repository.
Windows and Linux have a file and a signature each.

To decide for yourself, right-click the tray icon and untick **Install updates automatically**. The app then only tells
you when there is a new version.

## Check that your download matches this code

**Version 0.5.1 and older** were built before this repository existed, from slightly older code. They can't be matched
to it.

**From version 0.5.2**, the build gives the same file every time, so anyone can compare. (The Linux app starts with
version 0.7.0.)

1. Get the fingerprint (SHA-256) of the app you have. On Windows, in PowerShell:

   ```
   Get-FileHash "$env:LOCALAPPDATA\Programs\CML Companion\cml-companion.exe"
   ```

   On Linux:

   ```
   sha256sum ~/.local/bin/cml-companion
   ```

2. Compare it with `SHA256SUMS.txt` under that version in
   [Releases](https://github.com/shadowflee3/cml-companion-app/releases). The installed Linux app is
   `cml-companion-linux` in that list. Capital and small letters don't matter.
3. That only shows that you have the released file. To see that the released file was made from this code, build that
   version yourself, as described below. Or look under **Actions**, where GitHub built it and printed the same
   fingerprints: in the **Build** run of 0.5.2, and in the **Publish release** run of every version after it.

The match needs the same tools: Ubuntu 24.04 with its `mingw-w64`, `protobuf-compiler`, `nsis` and `musl-tools`
packages. If Ubuntu updates those, the fingerprint can change even though the code didn't.

Windows may say that the publisher is unknown. The app doesn't have a paid Microsoft code-signing certificate.

### How a version is published

This is how it works after 0.5.2:

1. A new version is prepared in the open, in a folder `releases/<version>`. It holds the notes, the expected
   fingerprints and the signatures. These are made elsewhere, because the signing key isn't on GitHub.
2. A maintainer starts **Publish release** under **Actions** by hand. Nothing else starts it.
3. GitHub builds the app from this code. It only makes a draft of the release if that build has the expected
   fingerprints, the signatures fit these files and this version, the changelog has the version and its date, and the
   version isn't out yet (`scripts/check-release.sh`).
4. The owner of this repository publishes the draft. From then on its files can't be changed.

An installed app doesn't update from GitHub. It gets the version once CML also puts it on cml.tools.

## Build it yourself

On Ubuntu 24.04, with [rustup](https://rustup.rs) installed:

```
sudo apt-get install protobuf-compiler gcc-mingw-w64-x86-64 nsis musl-tools
scripts/build-windows.sh
scripts/build-linux.sh
```

The app and the setup file for Windows, and the app and its archive for Linux, are then in `dist/`. Each script also
works alone, but the Windows one empties `dist/` first. They work in `/tmp/cml-companion-build` and
`/tmp/cml-companion-build-linux`. The build downloads CIG's Star Citizen SDK from [their
GitHub](https://github.com/cig-oss/starcitizen-sdk). No SDK code is copied into this repository.

An app you built yourself also installs CML's official updates. Turn automatic updates off to keep your own build.

## Check the code

Start with these:

| File | What it does |
|---|---|
| `src/settings.rs` | `may_send` says whether your settings on the site allow telemetry |
| `src/session/mod.rs` | The main loop. `may_send` adds the pause. `upload` sends the readings every 5 seconds. Apart from it, only `src/live/` and the locked Edge screen send telemetry |
| `src/privacy.rs` | Takes private fields out of the game's data |
| `src/tracker.rs`, `src/snapshot.rs` | Turn the game's data into events and a status |
| `src/gamelog.rs`, `src/kills.rs`, `src/party.rs`, `src/blueprints.rs` | Read blueprint and death lines, and who is in the party, from `Game.log` |
| `src/site.rs`, `src/pairing.rs` | Every request to the site, apart from updates |
| `src/update.rs`, `src/desktop/updates.rs` | Check and install updates |
| `src/address.rs` | Which addresses the app may talk to |
| `src/secret/`, `src/config.rs` | What is saved on your PC |
| `src/priority.rs` | Lets the game and other programs go first |
| `src/edge/mod.rs` | The Edge screen. `Stage::press` is the only function that presses something in the game |
| `src/edge/actions.rs` | What may be pressed |
| `src/chat/` | "Send my spot": types `/showlocation` into the game's chat and reads the answer. `typing.rs` is the only file that presses keys |
| `src/live/` | The readings in real time: when they are sent, and that only changes are |
| `src/edge/relay.rs` | The connection to cml.tools for the Edge screen: what is sent, and what is taken from it |
| `src/edge/seal.rs` | The lock on everything that goes through that connection |
| `src/edge/desk.rs` | What the page may ask for |
| `src/edge/org.rs` | Asks cml.tools for the op, ships and people that the page shows, and sends your danger reports and your spot |
| `src/edge/page/` | The page, as cml.tools serves it. It isn't a part of the app. `relay.js` gets the readings and sends the touches; `readings.js` lists every reading |
| `src/edge/page/drawn-ship.js` | The hologram: a drawing by Sokren (`sokren/`) with the ship's systems inside, or our own (`schematic.js`) |
| `src/edge/page/map/` | The star map. `routes.js` finds the ways, `travel.js` works out the times, `guide.js` follows your jumps |
| `src/desktop/` | What the tray menu offers and does, for both systems |
| `src/tray/` | Windows: the tray icon and the two windows |
| `src/linux/` | Linux: the tray icon, the page in the browser, installing and starting at sign-in |
| `src/linux/window.rs`, `src/linux/http.rs` | The small web server for that page, and who may use it |
| `src/prefixes.rs` | Linux: where the game may be |

To see what the app would send, without the game and without sending it:

```
cargo run -- mock-payloads
```

That prints the telemetry of a scripted test flight, with location, health and CrimeStat on. It doesn't show the kill
feed or the blueprint import: for those, see `event` in `src/kills.rs` and `add_blueprints` in `src/site.rs`.

`scripts/check.sh` runs the formatting check, the lints, the tests of the app and of its page, a check of the licence
list and a test of the script that checks a release. GitHub does the same after every change. It also sets the finished
apps up on Windows and Linux and uses them against a stand-in for cml.tools (`scripts/test-on-windows.ps1`,
`scripts/test-on-linux.py`), and measures what the app costs on Windows (`scripts/measure-on-windows.ps1`).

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
Star Citizen projects only, so that limit also covers the built app. Sokren's ship drawings in `src/edge/page/sokren/`
are under the [Mozilla Public License 2.0](licenses/MPL-2.0.txt). Other packages are listed in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
