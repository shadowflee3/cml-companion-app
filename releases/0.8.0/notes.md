Your readings on cml.tools now move in real time, and the Edge screen works in iCUE's URL widget. The last version under Releases was 0.5.2. Versions 0.6.0 and 0.7.0 were never published here, so their changes are in this one too.

**This version hasn't run with the real game or on a real Xeneon Edge yet.** It was tested with a stand-in for the game, on Windows and Linux. Please open an [issue](https://github.com/shadowflee3/cml-companion-app/issues) if something doesn't work for you.

**What changes for you**

- **Real time:** while you have your own readings open on cml.tools, the app sends up to 20 a second. When only others look, who may see them, it sends five a second, and none while nobody looks. What you don't share isn't in them.
- **CrimeStat:** you can share it now. It has a switch of its own on My profile and is off until you turn it on.
- **Edge screen:** a page for a touch screen, such as a Corsair Xeneon Edge, with everything the game tells about your ship, buttons for it, a star map with routes, **Report danger** and **Send my spot**. It is off until you tick **Edge screen through cml.tools** in the tray menu, also if you used it before. That gives you a link for iCUE's URL widget or a browser. The readings go through cml.tools, locked with a key that is only in your link. Whoever has the link can see them and press your buttons, so keep it to yourself.
- **The buttons** need **Game Telemetry Actions** set to **Yes** in Star Citizen. One touch presses one thing in the game, and nothing is pressed by itself. **Send my spot** types one command, `/showlocation`, into the game's chat on Windows, only when you tap it.
- **Linux:** the same app as on Windows, for Star Citizen in Wine or Proton.
- **Fixed:** after a death, your status goes back to alive when you have a new body.

The [readme](https://github.com/shadowflee3/cml-companion-app/blob/v0.8.0/README.md) says how all of it works, [PRIVACY.md](https://github.com/shadowflee3/cml-companion-app/blob/v0.8.0/PRIVACY.md) says what is sent, and all changes are in [CHANGELOG.md](https://github.com/shadowflee3/cml-companion-app/blob/v0.8.0/CHANGELOG.md).

**Install on Windows:** download `CML-Companion-Setup-0.8.0.exe` below and run it. It closes an older version and keeps your settings. Windows may say that the publisher is unknown, because the app has no paid Microsoft certificate.

**Install on Linux:** download `CML-Companion-0.8.0-linux-x86_64.tar.gz` below and unpack it. Open a terminal in the new folder and run `./cml-companion install`. It needs no admin rights.

**If you tried an early test build of 0.8.0,** install this one over it. The app doesn't see it as newer, because the number is the same.

**Check it:** the SHA-256 of each file is in `SHA256SUMS.txt`. The [readme](https://github.com/shadowflee3/cml-companion-app/blob/v0.8.0/README.md#check-that-your-download-matches-this-code) says how to compare it with your own build. `cml-companion.exe` and `cml-companion-linux` are the app on its own, and the `.sig` files are the signatures that automatic updates are checked with.
