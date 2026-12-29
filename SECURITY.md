# Security

## Report a problem

Please don't open a public issue for a security problem. On this repository's page, open **Security**, then **Report a
vulnerability**. Only the maintainer can see the report.

Say which version you have, what happens, and how to repeat it. Leave out passphrases, tokens and `config.json`.

If something may put players or the game at risk, CIG also asks to be told: see the [security page of their
SDK](https://github.com/cig-oss/starcitizen-sdk/blob/main/SECURITY.md).

## What protects you

- The app only talks to the site it is paired with, over `https://`, and checks the site's certificate. It doesn't
  follow redirects. (Plain `http://` only works for a test site on this PC.)
- The passphrase only goes to an address on this PC.
- An update must be newer, match the listed size and SHA-256, and carry an Ed25519 signature over the version and the
  SHA-256. The public key is in `src/update.rs`.
- Windows and Linux updates have a signature each. The app also refuses a file that is not a program for its own system.
- It runs without admin rights.
- **On Linux, the passphrase is only saved in the desktop's keyring**, never in a file. While it is typed, it goes from
  the page in your browser to the app on `127.0.0.1`. The page can't read it back.
- **On Linux, that page is served by the app itself**, to `127.0.0.1` only, at a port that changes with each start. The
  address that the app opens has a 256-bit key that works once, within two minutes. The page trades it for another key,
  which every request needs. Requests that come from another website are refused, and no other page may frame this one.
- **The Edge screen**, off by default, opens no port on this PC. The app makes one connection to cml.tools for it, and
  everything that goes through is locked with AES-256-GCM (`src/edge/seal.rs`). The keys follow from the 256-bit key in
  your link, one for each direction, so the site can't read a reading, make up a touch, or send a reading back as one.
  Each reading has a new stamp, and a touch only counts with a stamp of the last few seconds, and once. So the site
  can't use an old touch again either. The page's content security policy lets it load and send nothing elsewhere. Text
  from the game and from the site is only ever put in as text. The page passes a press on only within a few seconds of a
  real touch, click or key. The app presses only what is on its own list (`src/edge/actions.rs`), one action at a time.
- **Keys are pressed for one command only**, `/showlocation`, after a tap on the Edge screen (`src/chat/typing.rs`). The
  text is fixed in the app; nothing from the page, the site or the game can change it. Before each key the app checks
  that the window in front belongs to `StarCitizen.exe`.

## Known limits

- **The token in `config.json` isn't encrypted.** Programs that run as you can read it, as they can read most of your
  files.
- **Who holds the signing key controls updates.** With automatic updates on, you trust CML with what runs next. You can
  turn them off.
- **cml.tools decides what to do with the data it gets.** This repository can't show you what the site does.
- **The page of the Edge screen comes from cml.tools.** The lock keeps the site from reading what goes through. It
  doesn't help against a site that sends you another page on purpose, because a page can read its own link. Then
  somebody could see your readings and press the buttons on the app's list. If you don't want to trust the site with
  that, leave the Edge screen off.
- **Whoever has the link of your Edge screen can use it from anywhere.** Programs that run as you can also read its key
  from `config.json`. Untick the Edge screen and tick it again for a new link.
- **The app and the setup file have no Microsoft code-signing certificate.**
- **The connection to the game isn't encrypted.** That is how the game offers it, and it stays inside your PC. A program
  on your PC that takes the game's port (2942) before the game does could get the telemetry passphrase.
- **Windows looks for some system files next to a program first.** If you run the app from a folder where other
  downloads land, a harmful file there could be loaded with it. The setup file installs the app in a folder of its own.
- **On Linux, programs that run as you can see the address of the page while the browser opens it.** They could open the
  page before the browser does. You would notice, because your page then says that it is an old one. They could also ask
  an unlocked keyring for the passphrase, as for any other password in it.
- **Removing a PC here doesn't tell the site.** After **Unpair this PC**, also remove the PC on My profile.
- **`cml-companion run --mock <handle>`** sends a made-up test flight to your own account, if this PC is paired and
  sharing is on. It is there for testing.
