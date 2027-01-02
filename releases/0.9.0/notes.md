Op leads can now be warned when somebody they don't trust joins the party of an op. For that, members can let the app check their party. **It is off until you turn it on.**

**This version hasn't been used in a real op yet.** It was tested with a stand-in for the game and a made-up party, on Linux, and its own tests passed on Windows too. Please open an [issue](https://github.com/shadowflee3/cml-companion-app/issues) if something doesn't work for you.

**What changes for you**

- **Nothing, unless you turn it on.** The new switch is "Check my party during ops", on your profile page on cml.tools under App and sharing.
- **What it reads:** who is in your party, from the game's own `Game.log`. Only from an hour before an op until it ends.
- **What it sends:** for each other player in your party, the number that the game has for them, and their name if the log has it. So this is about other people, not only about you. It sends nothing else about them, such as where they are or what they do.
- **What cml.tools does with it:** it compares them with the op leads' blacklist of players and organizations, and looks up which organizations they show on their public RSI page. If something fits, leads get a warning on the site, on Discord and from their app, and see that it came from your app. The site writes nothing down about the others.
- **To stop it:** turn the switch off again. **Pause sharing** in the tray menu stops it too. It works on its own, also when you share no telemetry.
- **For op leads:** the app shows those warnings as a message.
- **On Linux:** a part that talks to the desktop is updated, because of two known security problems in it (RUSTSEC-2026-0740 and RUSTSEC-2026-0752). Another program on the same PC could make the app hang or use up its memory.

**What it can miss:** the game's log names only people who join after you. For those who were there before you, it has just their number. So it works best for whoever makes the party.

The [readme](https://github.com/shadowflee3/cml-companion-app/blob/v0.9.0/README.md#what-it-sends-and-when) lists everything that the app sends, and when. All changes are in [CHANGELOG.md](https://github.com/shadowflee3/cml-companion-app/blob/v0.9.0/CHANGELOG.md).

**Install on Windows:** download `CML-Companion-Setup-0.9.0.exe` below and run it. It closes an older version and keeps your settings. Windows may say that the publisher is unknown, because the app has no paid Microsoft certificate.

**Install on Linux:** download `CML-Companion-0.9.0-linux-x86_64.tar.gz` below and unpack it. Open a terminal in the new folder and run `./cml-companion install`. It needs no admin rights.

**Check it:** the SHA-256 of each file is in `SHA256SUMS.txt`. The [readme](https://github.com/shadowflee3/cml-companion-app/blob/v0.9.0/README.md#check-that-your-download-matches-this-code) says how to compare it with your own build. `cml-companion.exe` and `cml-companion-linux` are the app on its own, and the `.sig` files are the signatures that automatic updates are checked with.
