# FlyHub on Windows

Download `flyhub.exe` from the latest release and run it. Nothing to install for
the basics.

## Works out of the box

- Pad status, battery, firmware, active profile.
- The pad's four profile slots, the button remap, stick/trigger curves, the
  gyro → stick mapping, the ring light. These are written into the pad and
  keep working on any PC, without FlyHub.
- The CD2 dock: lighting, pictures, GIFs, "pad sleeps on the dock".
- Profile hotkeys (hold a modifier, press a button). The Xbox button cannot be
  a modifier on Windows (XInput does not report it); use View, a stick click…

## Trigger rumble (the game drives the trigger motors)

Windows has no way to see a game's rumble without a virtual controller, so
this needs two free drivers:

1. **ViGEmBus 1.22** — https://github.com/nefarius/ViGEmBus/releases
2. **HidHide** — https://github.com/nefarius/HidHide/releases

Then in **HidHide Configuration Client**:

- *Applications* tab: add `flyhub.exe`.
- *Devices* tab: tick **Flydigi Vader 5 Pro** (and the Xbox 360 controller entry
  that belongs to it), then tick **Enable device hiding**.

Start FlyHub. Games now see FlyHub's virtual pad, which mirrors your real one;
its rumble goes to the grips and, shaped by the mode you pick on the Triggers
tab, to the trigger motors.

Without HidHide a game sees two pads and may rumble the real one directly, so
the triggers stay quiet.

## FlyHub must stay running

There are no background services on Windows: trigger rumble, profile hotkeys,
battery warnings and the dock keeper all live in the app. The close button
minimises it; **Quit** in the top bar exits.

## Status

Built and smoke-tested under Wine (pad and dock are read over HID). The
ViGEm/HidHide path has not yet been run on a real Windows machine.
