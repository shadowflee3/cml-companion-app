# What CML Companion sends

This page describes the app in this repository. It also says what cml.tools does with the data, as of December 2026. The
website's code isn't in this repository.

[docs/telemetry-fields.txt](docs/telemetry-fields.txt) lists every field that the game offers, and when it is sent.

Everything goes to `https://cml.tools`. The app has no ads, no analytics and no other server.

## Always

| When | What is sent |
|---|---|
| The pairing window opens | PC name (`COMPUTERNAME`, up to 64 characters) and app version. After that, the pairing code and a one-time secret every 3 seconds, for up to 10 minutes |
| Paired and running, also while paused | A request for your settings, every 20 to 60 seconds, with this PC's token and the app version |
| 20 seconds after start, then every 6 hours | A request for the newest app version. While an update waits for the game to close, every 5 minutes |

Like any website, cml.tools also sees your IP address.

## Only while sharing is on

Sharing counts as on when your profile says so, uploads are on for the whole site, and, if you chose "only during ops", an
op is live. If the app can't read your settings, it sends nothing.

About every 10 to 20 seconds, and within seconds of a big change:

- Your in-game handle, and the time.
- Ship name, class, maker and type. Your seat, crew role and seat mode, like mining or turret.
- Hull, shields, fuel, speed, heading, vertical speed, G-force, air density, boost, landing gear, doors, lights, power,
  warnings, flight settings and master mode.
- Ship weapons and their state, weapon settings, decoys and noise.
- Quantum drive state, time and distance left.
- Alive, downed or dead. On foot, seated or in EVA.
- Events: session start and end, spawn, downed, death, respawn, seat and ship changes, quantum start and end, and how long
  you sat in each ship.
- Whether the game is loading or running, the game mode, and whether the pause menu is open.
- **Only if "Game Telemetry Debug Info" is on in the game:** your frame rate and frame times, video memory use, ping, packet
  loss, data rates, and the game server's performance.

## Only if you also tick location

- Place names and jurisdiction, and whether you are in an armistice zone.
- Quantum target and altitude.
- Your tracked contract: title, objective, giver, progress and time limit.
- Which game server you are on, if "Game Telemetry Debug Info" is on in the game.

The game doesn't give the app your exact position.

## Only if you also tick health

- Health, oxygen, heart rate, hunger, thirst, body temperature and intoxication level.
- Outside temperature, radiation, gravity, pressure, and whether the air is breathable.

## From Game.log, each with its own switch

These are off until you turn them on.

- **Blueprint import:** the names of blueprints in `Game.log` and in the `logbackups` folder. To recognise them, the app
  first gets the site's list of blueprints. This doesn't depend on telemetry sharing. **Pause sharing** stops the
  automatic import; **Import blueprints from game log now** still works, because you press it yourself.
- **Kill feed:** for deaths your game saw while the app was sharing: the time, who died, who killed them, the weapon and
  the damage type. The place only goes with location on. **This includes the names of other players.**

## Never

- Your aUEC balance and CrimeStat. `src/privacy.rs` removes them before anything is sent.
- The game's telemetry passphrase.
- Any other line of `Game.log`.
- New fields that CIG adds to the game later. The app only knows the fields of the SDK version it was built with.

## What stays on your PC

In `%APPDATA%\CML Companion`:

| File | What is in it |
|---|---|
| `config.json` | Site address, this PC's token, your handle, the game folder and your choices. The token isn't encrypted. It can read your sharing settings and send data as you, but it can't sign in to your account |
| `passphrase.bin` | The game's telemetry passphrase, encrypted by Windows for your account |
| `kill-lines-unread.txt` | Up to 50 death lines the app couldn't read. Never sent |

"Start with Windows" adds one entry to your account's `Run` list in the registry.

**Unpair this PC** deletes the token, your handle, the passphrase and the unread death lines.

## On cml.tools

- **Signed-in members with access** can see ships, seats, hull, shields, fuel, state, flight hours and who killed whom.
- **Op leads and org admins only** can see location and health.
- **Rescue alerts** are off unless an org admin turns them on. During an op, the site then posts to a channel on the org's
  Discord when a member goes down, dies or has low hull: the member's name, their ship and the op.
- Events are kept for 1 year and status history for 30 days. Of the full game data, only the newest is kept.
- **My profile** can delete all your telemetry.
