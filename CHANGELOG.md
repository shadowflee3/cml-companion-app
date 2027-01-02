# Changes

## 0.9.0 (not published yet)

- New: **Check my party during ops**. **It is off until you turn it on** on your profile page on cml.tools. From an hour
  before an op until it ends, the app reads in `Game.log` who is in your party, and sends the other players' names and
  the game's numbers for them to cml.tools. Nothing else about them is sent. The site compares them with the op leads'
  blacklist of people and organizations, and looks at the organizations on their public RSI page. Leads get a warning
  when something fits. The site writes nothing down about the others. It works on its own, also with sharing off, and
  **Pause sharing** stops it.
- Op leads get a message from the app when somebody from their blacklist, or a member of an organization on it, is in
  the party of an op.
- On Linux: the part that talks to the desktop (zbus) is updated, because of two known problems in it. Another program of
  yours could make the app hang or use up its memory (RUSTSEC-2026-0740 and RUSTSEC-2026-0752).

## 0.8.0 (December 29, 2026)

- **Your telemetry in real time.** While you have your own readings open on cml.tools, the app sends up to 20 a second,
  which is every reading that the game makes. When only others look, it sends five a second, and none while nobody
  looks. Only what changed is sent. The site passes these on and doesn't store them. What you don't share isn't in them.
- The ordinary uploads come every 5 seconds now, in an op or not. Before, it was every 10 to 20 seconds. The site
  decided that, so it is also so with older versions.
- When you change on the site what you share, the app hears it at once. Before, that took up to a minute.
- New: **CrimeStat** can be shared, with a switch of its own on the site. It is off until you turn it on.
- The **Edge screen** now goes through cml.tools, locked with a key that is only in your link. The site can't read it.
  iCUE shows it in its **URL** widget, and it also works on a tablet. The app serves no page for it any more and opens
  no port.
- It shows every reading of the game, four times a second, and has a view with all of them: your body, your place, your
  contract, your ship's systems, your PC and the server.
- **It is off after this update, also if you used it before**, because it shows more now and goes another way. Tick
  **Edge screen through cml.tools** in the tray menu to say yes. You get a new link. Each time you tick it, the link is
  a new one, and the old one stops working.
- While it is off, there is no connection for it and nothing is prepared for it. **Pause sharing** closes it too.
- The hologram has the shape of your ship for 240 ships, from the drawings that Sokren made by hand for
  [SC Telemetry Deck](https://github.com/Sokren/sc-telemetry-deck) (MPL 2.0). The others keep our own simpler drawing.
- New on the Edge screen: **Map**, a star map of Stanton, Pyro and Nyx with your own ship on it. Pick where you want to
  go and choose one of three ways: the fastest, one that comes in from the side to avoid pirates, or one around reported
  danger. Then the map takes you there jump by jump, and goes on by itself when you arrive. You still pick each place in
  the game's own star map, because the game takes no destination from an app.
- New on the Edge screen: **Report danger**. Members on your game server get a warning about an interdiction, pirates or
  another danger, for an hour. The app shows it as a message too, also without an Edge screen.
- New on the Edge screen: **Send my spot**, for when you need a rescue. Who comes to help gets your exact position, and
  the way there. The game only tells that position when `/showlocation` is typed in its chat. **So on Windows the app
  types that for you, only when you tap the button.** On Linux you type it yourself and paste the answer. PRIVACY.md
  says what is sent, who sees it and when it is deleted.

## 0.7.0 (December 26, 2026)

- New: the app runs on Linux, with the same choices as on Windows. It is one file for every distribution, installs with
  one command and needs no admin rights. See "On Linux" in the README for what has been tried and what hasn't.
- Windows and Linux updates each have their own file and signature. The app says which system it runs on when it looks
  for an update.
- Version 0.6.0 was never published, so this version also brings the changes below to everyone who has 0.5.2.

## 0.6.0 (not published, part of 0.7.0)

- New: **Edge screen on this PC** in the tray menu, off until you turn it on. It shows a page for a touch screen, such
  as a Corsair Xeneon Edge, with live readings of your own ship and buttons for it. Each touch presses one action in the
  game. It needs **Game Telemetry Actions** set to Yes in the game. See the README for how it works and what it can't
  do.
- Until now the app never pressed anything in the game. That is still so while the Edge screen is off.
- After a death, the status goes back to alive when you have a new body. Before, it could stay dead until you restarted
  the app, because the game doesn't always report a respawn.

## 0.5.2 (December 24, 2026)

The first version with public code. It fixes what a review of the code found.

- With sharing off, with no op live, or with uploads off, the app now sends no telemetry at all. Before, it still sent
  it and cml.tools threw it away.
- **Pause sharing** stays on after a restart. Before, a restart or an automatic update started sharing again.
- The kill feed only sends deaths from after sharing starts. Before, it began with everything in the current `Game.log`.
- When you turn location off, places that were waiting to be sent are dropped.
- **Unpair** also deletes the saved passphrase, your handle and the unread death lines.
- The uninstaller can delete your settings.
- The app doesn't follow redirects, and only pairs with an `https://` site.
- The passphrase can only be sent to an address on this PC.
- Downloads of updates stop as soon as they are bigger than listed.
- The setup file includes the licences.
- The same source and the same tools now always build the same file.

Later reviews of the code led to these changes:

- When the game closes, the app stops sending. Before, it could keep sending the last status until you quit it.
- If the app can't read your settings from the site for 90 seconds, it stops sending until it can.
- A pause also counts when it is over before a slow upload ends. `cml-companion run` respects the pause too.
- When you turn the kill feed off, deaths that were waiting to be sent are dropped.
- The app keeps working when the game restarts. Before, it could ignore the new game until you restarted the app too.
- Events are kept during a slow upload and while the site restarts, and a long queue is sent in parts.
- An automatic update checks again, after its download, that the app isn't connected to the game.
- `Game.log` is looked for each time the game connects, not only when the app starts. With several copies of the game,
  the app follows the one played last.
- A crash can't damage the settings file any more. If the file can't be read for a moment, the app acts as if sharing is
  paused and automatic updates are off.
- `cml-companion unpair` closes the tray app, which still held the token. `cml-companion run` and the tray app no longer
  run at the same time.
- Hours in a ship also count when you start the app, or resume sharing, while you already sit in it.
- Blueprint import reads each old game log once, at low priority, and beside the uploads. Before, it read all of them
  again each time the game connected, at full speed, while the game was loading.
- The threads that read telemetry and upload have a lower priority than the game.
- `cml-companion status` shows each setting on its own line, and an unknown command is an error.
