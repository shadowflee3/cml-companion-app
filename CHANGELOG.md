# Changes

## 0.5.2 (not released yet)

The first version with public code. It fixes what a review of the code found.

- With sharing off, with no op live, or with uploads off, the app now sends no telemetry at all. Before, it still sent it
  and cml.tools threw it away.
- **Pause sharing** stays on after a restart. Before, a restart or an automatic update started sharing again.
- The kill feed only sends deaths from after sharing starts. Before, it began with everything in the current `Game.log`.
- When you turn location off, places that were waiting to be sent are dropped.
- **Unpair** also deletes the saved passphrase, your handle and the unread death lines.
- The uninstaller can delete your settings.
- The app doesn't follow redirects, and only pairs with an `https://` site.
- The passphrase can only be sent to an address on this PC.
- Downloads of updates stop as soon as they are bigger than listed.
- The setup file includes the licences.
- The same source now always builds the same file.
