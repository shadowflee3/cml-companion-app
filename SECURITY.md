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
- It runs without admin rights.

## Known limits

- **The token in `config.json` isn't encrypted.** Programs that run as you can read it, as they can read most of your
  files.
- **Who holds the signing key controls updates.** With automatic updates on, you trust CML with what runs next. You can
  turn them off.
- **cml.tools decides what to do with the data it gets.** This repository can't show you what the site does.
- **The app and the setup file have no Microsoft code-signing certificate.**
- **The connection to the game isn't encrypted.** That is how the game offers it, and it stays inside your PC. A program
  on your PC that takes the game's port (2942) before the game does could get the telemetry passphrase.
- **Windows looks for some system files next to a program first.** If you run the app from a folder where other
  downloads land, a harmful file there could be loaded with it. The setup file installs the app in a folder of its own.
- **Removing a PC here doesn't tell the site.** After **Unpair this PC**, also remove the PC on My profile.
- **`cml-companion run --mock <handle>`** sends a made-up test flight to your own account, if this PC is paired and
  sharing is on. It is there for testing.
