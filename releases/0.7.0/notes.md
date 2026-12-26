CML Companion now runs on Linux too, and it can show a page with buttons for your own ship on a small touch screen. The version before this one is 0.5.2. Version 0.6.0 was never published, so its changes are in here.

**What changes for you**

- **New, the Edge screen:** a page for a touch screen, such as a Corsair Xeneon Edge, with live readings of your own ship and buttons for it. It is off until you tick **Edge screen on this PC** in the tray menu. That copies a link, which you paste into iCUE or open in a browser on the same PC.
- **The buttons** need **Game Telemetry Actions** set to **Yes** in Star Citizen. One touch presses one thing in the game. Nothing is pressed by itself, and nobody else can press anything in your ship. If you don't turn the Edge screen on, the app still never presses anything.
- **New, Linux:** the same app as on Windows, for Star Citizen in Wine or Proton. On a desktop without a tray, open it from your list of apps.
- **Fixed:** after a death, your status goes back to alive when you have a new body.

The Linux app hasn't been tried with the real game yet, only with a stand-in for it. Please open an [issue](https://github.com/shadowflee3/cml-companion-app/issues) if something doesn't work for you. The readme says more about the [Edge screen](https://github.com/shadowflee3/cml-companion-app/blob/v0.7.0/README.md#the-edge-screen-buttons-for-your-own-ship) and about [Linux](https://github.com/shadowflee3/cml-companion-app/blob/v0.7.0/README.md#on-linux), and all changes are in [CHANGELOG.md](https://github.com/shadowflee3/cml-companion-app/blob/v0.7.0/CHANGELOG.md).

**Install on Windows:** download `CML-Companion-Setup-0.7.0.exe` below and run it. It closes an older version and keeps your settings. Windows may say that the publisher is unknown, because the app has no paid Microsoft certificate.

**Install on Linux:** download `CML-Companion-0.7.0-linux-x86_64.tar.gz` below and unpack it. Open a terminal in the new folder and run `./cml-companion install`. It needs no admin rights.

**Check it:** the SHA-256 of each file is in `SHA256SUMS.txt`. The [readme](https://github.com/shadowflee3/cml-companion-app/blob/v0.7.0/README.md#check-that-your-download-matches-this-code) says how to compare it with your own build. `cml-companion.exe` and `cml-companion-linux` are the app on its own, and the `.sig` files are the signatures that automatic updates are checked with.
