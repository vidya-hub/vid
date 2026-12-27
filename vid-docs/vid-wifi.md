# Wi-Fi and the panel

## The panel

Swipe down from the top edge of any screen, or tap the time on Home. It has switches for Wi-Fi and Tailscale (once there is a key) and a slim bar for the front light, the same as in Settings. The menu of a page has the same bars for the light, the text size, the line spacing and the margins. A bar follows the finger; the light does so too, and the page changes once, when the finger is gone. Swipe up or tap beside it to put it away.

This Kindle has no other radio that vid uses, so switching Wi-Fi off is the same as airplane mode.

## Networks

Tap the network's name in the panel, or Wi-Fi in Settings.

- Networks the Kindle knows come first, then the strongest.
- A tap joins one that is known or open. Others ask for the password, typed on vid's keyboard.
- The dots beside a known network lead to "Forget it".
- When something needs the internet and there is none, the message has a Wi-Fi button.

**Passwords** go into the input of the Kindle's own program and nowhere else: not into its arguments, not into a log, not onto the disk by vid. vid never reads the passwords the Kindle keeps. Names of networks are not logged either.

**Not possible in vid yet:** hidden networks, offices that also ask for a user name, and names or passwords with `"` or `\`, which vid does not know how to give to the Kindle's program safely. Join such a network once on the Kindle's own screens; after that vid can use it.

## How it works

`vid-sync/src/wifi.rs` runs Amazon's `lipc-get-prop`, `lipc-set-prop` and `lipc-hash-prop` in the background, each for 8 seconds at most.

| What | How |
|---|---|
| On and off | `com.lab126.cmd wirelessEnable` and `com.lab126.wifid enable` |
| State | `cmState`, `currentEssid` |
| Search | `scan`, then `scanState` until it is idle, then `scanList` |
| Join | `createProfile`, then `cmConnect`; the state says if it worked |
| Forget | `deleteProfile` |

The names come from [KOReader's code for the Kindle](https://github.com/koreader/koreader/blob/master/frontend/device/kindle/device.lua) and [Kindle Modding](https://kindlemodding.org/kindle-apps-and-services/com.lab126.cmd.html), read for facts only. A wrong password is removed again, or the Kindle would go on trying it.

## Checks

`vid/tests/wifi.rs` does all this with pretend programs. **Not yet tried on the real Kindle.** If something fails there, lines that start with `Wi-Fi:` in vid's log name the program and the property.
