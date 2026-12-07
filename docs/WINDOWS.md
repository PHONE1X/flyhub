# Windows: how the trigger rumble works there

On Linux the story is short: the kernel's controller driver is the one place a
game's rumble request is visible, so a probe on `xpad_play_effect` sees it and
FlyHub writes the four-motor frame. Windows has no such seam — XInput hides the
rumble request inside `XInputSetState` and there is no kernel function an
unsigned tool can watch without shipping a driver.

So Windows takes the route every controller tool takes: **feed the game a
virtual pad, and use that pad's rumble callback as the event source.**

```
game ──XInput──► virtual Xbox 360 pad (ViGEmBus) ──rumble callback──► FlyHub
                                                                       │
real pad: hidden from the game by HidHide ◄──── 0x12 frame ────────────┘
```

## What the user has to install

Two drivers, both from Nefarius, both free:

1. **ViGEmBus 1.22.0** — creates the virtual Xbox 360 pad. The project was
   retired on 2 November 2023 over a trademark dispute, but 1.22.0 is
   WHQL-signed, still loads on Windows 10 and 11 (including 24H2 with HVCI),
   and is what DS4Windows, x360ce and Parsec ship. There is no free successor:
   Nefarius's VirtualPad is a commercial framework for business partners.

2. **HidHide** (1.5.x) — hides the *real* controller from games and whitelists
   FlyHub. Without it a game sees two pads and reads every press twice. Hiding
   an XInput device needs **both** instance paths (`HID\VID_37D7...` and
   `USB\VID_37D7...`), because XInput can open the USB base container and walk
   around a HID-only cloak — this is a known limitation of the HidHide GUI and
   is why the CLI exists.

Both are separate downloads. FlyHub checks for them and says what is missing
instead of silently doing nothing.

## What can go wrong

* **Anti-cheat.** A virtual pad is a virtual pad; some competitive games refuse
  them. Nothing FlyHub can do about that, and it is the reason the trigger
  rumble is an opt-in feature rather than the default.
* **Steam Input.** With Steam Input on, Steam presents its *own* virtual pad and
  the game may bind to that one instead. Turn Steam Input off for the game, or
  let Steam handle the pad and accept that the trigger rumble will not fire —
  Steam's virtual pad does not forward the rumble request to us.
* **Two pads.** If HidHide is not configured, the game lists the controller
  twice. The fix is the cloak, not a restart.
* **Trigger depth.** The physical pad is still readable by FlyHub (that is what
  the whitelist is for), and its vendor report carries both trigger axes. The
  offsets in `engine/windows.rs` come from the same stream measured on Linux and
  have not been checked on Windows yet; the first Windows user should watch the
  Rumble lab while pulling a trigger.

## What is verified and what is not

| Part | Linux | Windows |
|---|---|---|
| Dock: identity, switches, lighting, frames | verified on hardware | same code, untested on hardware |
| Pad: identity, battery, XInput mode | verified on hardware | same code, untested |
| Trigger rumble source | verified (kprobe) | **not written yet** — needs the `vigem` feature |
| Trigger depth | verified (evdev) | untested offsets |

The dock and pad command paths are platform-free: `hidapi` opens the same
vendor collection on both systems, and the `5A A5` framing does not care which
OS writes it. The only Windows-specific code is the rumble source.

## Building the Windows part

```
npm run tauri build -- --target x86_64-pc-windows-msvc --features vigem
```

`ViGEmClient.dll` has to sit next to the executable; the installer fetches it
from the ViGEmBus release. Without the feature the app still runs — the Triggers
page then reports "levels source: depth only" instead of pretending.
