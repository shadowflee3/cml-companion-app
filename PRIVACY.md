# What CML Companion sends

This page describes the app in this repository. It also says what cml.tools does with the data, as of December 2026. The
website's code isn't in this repository.

[docs/telemetry-fields.txt](docs/telemetry-fields.txt) lists every field that the game offers, and when it is sent.

Everything goes to `https://cml.tools`. (`cml-companion pair --site` can name another site; nothing else changes that.)
The app has no ads, no analytics and no other server.

## Always

| When | What is sent |
|---|---|
| The pairing window opens. It opens by itself when you start the app and haven't paired yet | PC name (`COMPUTERNAME` on Windows, the host name on Linux, up to 64 characters) and app version. After that, the pairing code and a one-time secret every 3 seconds, for up to 10 minutes |
| Paired and running with the passphrase entered, also while paused | A request for your settings, every 20 to 60 seconds, with this PC's token and the app version |
| 20 seconds after start, then every 6 hours. Every 5 minutes after a failed check, or while an update waits until the app isn't connected to the game | A request for the newest app version, which says if you have Windows or Linux. This also happens before you pair, and with automatic updates off |
| An update is installed | A request for the new app file |
| You turned on the Edge screen, and its page is open | A request for your org's op, ships and people, every 5 to 15 seconds. For that the app first gets a key, with this PC's token. If you touch **I'm on it** for someone who needs help, or take that back, the site hears that too |

Every request says which app version you have. Like any website, cml.tools also sees your IP address.

## Only while sharing is on

Sharing counts as on when your profile says so, uploads are on for the whole site, and, if you chose "only during ops",
an op is live. **Pause sharing** in the tray menu stops it on this PC, whatever the site says.

The app sends nothing until it has read your settings. If it can't read them again for 90 seconds, it stops sending
until it can. If the site can't be reached, up to 2,000 events wait in memory and are sent later, if your settings still
allow it.

The site says how often to send. At the moment that is about every 10 to 20 seconds. The app never accepts less than 5
seconds. After a big change, such as a new seat or a death, it sends within a few seconds. It sends:

- Your in-game handle, and the time.
- Ship name, class, maker and type. Your seat, crew role and seat mode, like mining or turret.
- Hull, shields, fuel, speed, heading, vertical speed, G-force, air density, boost, landing gear, doors, lights, power,
  warnings, flight settings and master mode.
- Ship weapons and their state, weapon settings, decoys and noise.
- Quantum drive state, time and distance left. This goes out with location off too. Your destination doesn't, but
  someone who knows the system could guess the route of a jump from its distance.
- Alive, downed or dead. On foot, seated or in EVA. To see that someone was revived or has a new body, the app looks
  at your health on your PC, also with health off. The numbers aren't sent then.
- Events: session start and end, spawn, downed, death, respawn, seat and ship changes, quantum start and end, and how
  long you sat in each ship.
- Whether the game is loading or running, the game mode, and whether the pause menu is open.
- **Only if "Game Telemetry Debug Info" is on in the game:** your frame rate and frame times, video memory use, ping,
  packet loss, data rates, the in-game clock, and the game server's performance.

## Only if you also tick location

- Place names and jurisdiction, and whether you are in an armistice zone.
- Quantum target and altitude.
- Your tracked contract: its id, title, objective, giver, progress and time limit.
- Which game server you are on, if "Game Telemetry Debug Info" is on in the game.

The game doesn't give the app your exact position.

## Only if you also tick health

- Health, oxygen, heart rate, hunger, thirst, body temperature and intoxication level.
- Outside temperature, radiation, gravity, pressure, and whether the air is breathable.

## From Game.log, each with its own switch

These are off until you turn them on.

- **Blueprint import:** the names of blueprints in `Game.log` and in the `logbackups` folder. The app also gets the
  site's list of blueprints, to recognise them if your game isn't in English. This doesn't depend on telemetry sharing.
  **Pause sharing** stops the automatic import until you resume. Blueprints you got in the meantime are added then.
  **Import blueprints from game log now** also works while paused, because you press it yourself.
- **Kill feed:** for deaths your game saw while the app was sharing: the time, who died, who killed them, the weapon and
  the damage type. The place only goes with location on. **This includes the names of other players.**

## The Edge screen, only if you turn it on

This is a page with your ship, your readings and buttons, for a touch screen on this PC. It is off until you tick **Edge
screen on this PC** in the tray menu and say yes. While it is off, nothing listens and nothing is prepared for it.

- **The app shows it on this PC only**, at `127.0.0.1`. Other devices can't open it.
- **The page is part of the app.** It doesn't come from cml.tools or from any other site, and the browser keeps it from
  loading or sending anything elsewhere.
- **It shows everything that the game tells the app**, also what you don't share: your health, where you are, your
  contract, your aUEC balance and your CrimeStat. None of that is sent anywhere for it. What goes to cml.tools stays as
  described above. If others can see your screen, for example on a stream, they can read it there.
- It also works while sharing is paused, because nothing is uploaded for it.
- **Your touches go to the game only.** cml.tools doesn't hear which buttons you press. The one exception is **I'm on
  it**, because its use is that the others see it.
- **The org's op, ships and people** are what you may see on cml.tools. The app asks for them with a key of its own,
  which can only look and answer a call for help. You can turn this off on **My profile**.
- **Your choices on the page** stay in the browser that shows it: the buttons in **Quick**, the last tab and your last
  ship. So do ship models that you load from RSI's Fan Kit.

## Never

- Your aUEC balance and CrimeStat. The game includes them in its data; `src/privacy.rs` removes them.
- The game's telemetry passphrase.
- Any other line of `Game.log`.
- On Linux, the names of your running programs and folders. The app only looks through them to find the game.
- New fields that CIG adds to the game later. The app only knows the fields of the SDK version it was built with.

## What stays on your PC

In `%APPDATA%\CML Companion` on Windows, and `~/.config/CML Companion` on Linux:

| File | What is in it |
|---|---|
| `config.json` | Site address, this PC's token, your handle, the game folder, your choices, and the key in the link of the Edge screen, which is only of use on this PC. The token isn't encrypted. It can read your sharing settings, send data as you, and open your side screen on cml.tools, but it can't sign in to your account |
| `config.lock`, `config.new` | An empty file, and a copy of `config.json` that is only there while it is being saved |
| `passphrase.bin`, only on Windows | The game's telemetry passphrase, encrypted by Windows for your account |
| `kill-lines-unread.txt` | Up to 50 death lines the app couldn't read. Never sent |

On Linux the passphrase is in your desktop's keyring, as "CML Companion: Star Citizen telemetry passphrase". Without a
keyring, it isn't saved.

**Start with Windows** adds one entry to your account's `Run` list in the registry. It is ticked at the end of the
setup, so untick it there or in the tray menu if you don't want it. On Linux, `cml-companion install` turns **Start when
I sign in** on, which adds the file `cml-companion.desktop` to `~/.config/autostart`.

**Unpair this PC** deletes the token, your handle, the passphrase, the key of the Edge screen and the unread
death lines. The site isn't told. To make the token useless there as well, remove this PC on **My profile**.

## On cml.tools

- **Org members** can see ships, seats, hull, shields, fuel, state, flight hours and who killed whom. The org's admins
  choose which Discord role a member needs for that. You can use the app without that role, but you won't see other
  members' data.
- **Op leads and org admins only** can see location, contract, game server and health.
- **Only you** see the names of your PCs on My profile. Like everything on the site, they are stored in its database,
  which its admin can read.
- **Rescue alerts** are off unless an org admin turns them on. During an op, the site then posts to a channel on the
  org's Discord when a member goes down, dies or has low hull: the member's name, their ship and the op.
- Events are kept for 1 year and status history for 30 days. Of the full game data, only the newest is kept.
- **My profile** can delete all your telemetry. That doesn't include your blueprint list, which you can edit on My
  profile, or a death that another member's kill feed reported.

CIG's developer terms limit what may be done with telemetry. See "Before you agree" in the [README](README.md).

## Questions

See "Questions and problems" in the [README](README.md).
