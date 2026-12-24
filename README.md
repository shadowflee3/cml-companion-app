# CML Companion

CML Companion is a small Windows app for members of CML, a Star Citizen org. It reads the game data that Star Citizen
offers on your own PC and, if you say yes, sends it to [cml.tools](https://cml.tools). The org uses it during ops to see
who is flying what, whose ship is damaged and who needs a rescue.

The code is here so that you, or someone you trust, can check what the app does before you run it.

This project is unofficial and independent. It is neither endorsed nor supported by Roberts Space Industries or Cloud
Imperium Games.

## What it reads on your PC

- **Star Citizen's Game Telemetry.** This is an official feature that you turn on in the game's options. The app connects
  to it at `127.0.0.1`, which means "this PC only".
- **`Game.log`**, a text file the game writes. The app looks for it in the usual Star Citizen folders. It only reads what
  is in it if you turned on blueprint import or the kill feed.
- **Your PC's name**, so you can tell your PCs apart on your profile.
- **Its own settings**, in `%APPDATA%\CML Companion`.

It doesn't read the game's memory, control the game, or ask for your RSI password.

## What it sends, and when

Everything goes to `https://cml.tools` and nowhere else. [PRIVACY.md](PRIVACY.md) lists it all.

| What | When |
|---|---|
| A pairing request with your PC's name and the app version | When you open the pairing window |
| Your ship, seat, hull, shields, fuel, weapons, flight data, and whether you are alive, downed or dead | Only while sharing is on |
| Where you are, your contract, and your game server | Only if you also tick location |
| Health, oxygen and other body readings | Only if you also tick health |
| Blueprint names from `Game.log` | Only if you turn on blueprint import |
| Who killed whom, with the weapon, from `Game.log`. This includes other players' names | Only if you turn on the kill feed |
| A check for a new app version | 20 seconds after it starts, then every 6 hours |

Your aUEC balance and CrimeStat never leave your PC. Neither does the game's telemetry passphrase.

Sharing can be "only during ops" or "whenever I play". You choose on cml.tools.

**Before you agree:** CIG's developer licence says that telemetry should stay on the player's PC and should not be pooled
across players. cml.tools shows you this risk on the pairing page, before you tick the box.

## How to stop it

- **For now:** right-click the tray icon and choose **Pause sharing**. It stays paused after a restart.
- **For good:** choose **Unpair this PC** in the same menu. This also deletes the saved passphrase.
- **On the site:** **My profile** on cml.tools can turn sharing off, remove a PC, and delete all your telemetry. The app
  notices a change on the site within about a minute.
- **Remove the app:** use Windows **Settings > Apps**. The uninstaller asks if your settings should go too.

## Updates

The app installs its own updates while Star Citizen isn't connected. An update must come from cml.tools and carry a
signature made with CML's private key. That key isn't on the website and isn't in this repository.

To decide for yourself, right-click the tray icon and untick **Install updates automatically**.

## Check that your download matches this code

**Version 0.5.1 and older** were built before this repository existed, from slightly older code. They can't be matched to
it.

**From version 0.5.2**, the build gives the same file every time, so anyone can compare:

1. On your PC, open PowerShell and get the fingerprint of the file you have:
   `Get-FileHash .\cml-companion.exe`
2. Build that version yourself, as described below, or open the **Build** run for that version under **Actions**. Both
   print the fingerprint of `cml-companion.exe`.
3. If the two match, your file was made from this code.

The match needs the same tools: Ubuntu 24.04 and its MinGW-w64 packages. If Ubuntu updates those, the fingerprint can
change even though the code didn't.

Windows may say that the publisher is unknown. The app doesn't have a paid Microsoft code-signing certificate.

## Build it yourself

On Ubuntu 24.04, with [rustup](https://rustup.rs) installed:

```
sudo apt-get install protobuf-compiler gcc-mingw-w64-x86-64 nsis
scripts/build-windows.sh
```

The app and the setup file are then in `dist/`. To run the tests:

```
cargo test --locked
```

The build downloads CIG's Star Citizen SDK from [their GitHub](https://github.com/cig-oss/starcitizen-sdk). No SDK code is
copied into this repository.

An app you built yourself also installs CML's official updates. Turn automatic updates off to keep your own build.

## Where to look in the code

| File | What it does |
|---|---|
| `src/main.rs` | Pairing, and the main loop. `may_send` decides if anything may be sent; `upload` is the only place that sends telemetry |
| `src/full.rs` | Removes private fields from the game data before it is sent |
| `src/track.rs` | Turns game data into events and a status |
| `src/gamelog.rs`, `src/kills.rs` | Read blueprint and death lines from `Game.log` |
| `src/update.rs` | Checks and installs updates |
| `src/secret.rs` | Saves the game passphrase, encrypted by Windows |
| `src/tray.rs` | The tray icon, menu and windows |

## Questions and problems

Open an issue here for a bug or a privacy question. For a security problem, see [SECURITY.md](SECURITY.md) and please
don't post it publicly.

## Licence

The code in this repository is under the [MIT licence](LICENSE). CIG's SDK, which the app is built with, has its own
licence: the [Star Citizen Developer Terms](licenses/STAR-CITIZEN-DEVELOPER-TERMS.txt). It allows free, non-commercial
Star Citizen projects only, so that limit also covers the built app. Other packages are listed in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
