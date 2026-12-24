# FlyHub

A companion app for Flydigi controllers (Vader 5 Pro and the XInput family) and
the Flydigi CD2 charging dock. Linux and Windows, one window, no vendor cloud.

![FlyHub](docs/screenshot.png)

## What it does

**Controller**
- Identity, firmware, battery, and the XInput-mode assertion the pad needs to
  hand its buttons to the system instead of to Steam or reWASD.
- Per-motor rumble test, so a silent trigger motor can be told apart from a bad
  setting.
- Ring lighting written into the active slot and committed to the pad flash
  (command 166), so "off" survives sleep and a power cycle.
- Native gyroscope mode: the real IMU stream (5A A5 EF) drives the mouse and/or
  a loopback CemuHook DSU server (UDP 26760); the on-pad gyro→stick profile
  mapping stays available for use without any software.

**Charging dock (CD2)**
- The four on-device switches: Power Display, Lighting Sync, Sleep While
  Charging ("Intelligent start"), Close With System — named for what they
  actually do, not just the vendor's label.
- Eight lighting effects with live brightness, frame interval and colours.
- **Fix green sparks** for generated effects: keeps every non-zero channel at
  32 or above. Below that
  the three dies inside each LED are not equally visible and green lights first,
  so a fading animation shows moving green specks instead of a smooth fade.
  The charging loop also keeps every channel at or above 32 and never goes dark.
- Frame uploader: the cat animation, a clock, and anything else you can draw on
  the 162-LED wedge.
- The native Rust `--dock-keeper` watches the dock's own contact reports (not
  the receiver's USB presence). Two stable reports with charging current start
  one small, seamless 8-frame amber loop. It is not re-uploaded when the
  reported battery step changes. An empty dock never sends a false
  confirmation; the saved picture returns as one still frame while the
  controller is online, and its full animation after the gamepad goes offline.
  Short charging interruptions are ignored so a reconnect cannot alternate
  the picture with the charging loop.
- `flyhub --dock-status` prints a read-only JSON contact/charge snapshot without
  opening a window. The confirmation can be disabled on the Dock page.

**Profiles**
- The pad's own four slots, read and written: any of the nine extra buttons
  (M1–M4, C, Z, LM, RM, O) to any target, written into the controller's flash so
  it works with no software running, on any OS.
- A write counter is shown for what it is; the whole 840-byte blob is carried
  through untouched, so macros and curves survive an edit.
- Keep-awake: the pad leaves the USB bus entirely when it sleeps, and cannot be
  woken by a command, so the app can turn sleep off for long sessions.

**Adaptive triggers**
- The two grip motors' rumble carried into the two trigger motors, shaped by how
  far the trigger is pulled: silent when released (that is the plastic rattle),
  ramping in, a detent click past halfway, and an impact punch.
- Honest about what it is: these are rumble motors. Nothing pushes back on your
  finger the way a DualSense does.

## Install

**Linux** — download the `.deb` (or the AppImage) and install it, then run the
engine installer once:

```bash
sudo ./packaging/linux/install-engine.sh
```

The engine is a small root service that owns a kernel probe on the controller
driver and the socket the app talks to. It is a separate explicit step because
a package that quietly starts a root service making kernel probes is not
something to ship silently — and the app says so on the Triggers page when it is
not installed.

**Windows** — download the installer. The trigger rumble needs two drivers
(ViGEmBus and HidHide); see [docs/WINDOWS.md](docs/WINDOWS.md). The dock and
controller pages work without them.

## Build from source

```bash
npm install
npm run tauri dev          # development window
npm run tauri build        # deb + AppImage (Linux), NSIS installer (Windows)
```

Rust 1.80+, Node 20+. On Linux the webview needs `webkit2gtk-4.1`.

## Command line

The same binary also works without a window, which is handy for scripts and for
checking the backend:

```
flyhub devices
flyhub pad status | xinput | rumble <gL> <gR> <tL> <tR>
flyhub dock show | switch <name> on|off | light <mode> [brightness] [period]
flyhub dock off | cat | clock
flyhub --engine            # the service (root)
flyhub engine-status
```

## How it works

Both devices speak the same `5A A5` envelope with an 8-bit sum checksum and a
32-byte report; the controller's vendor collection is usage page `0xFFA0` and
the dock declares no report ids at all. Command ids, offsets and the lighting
frame format come from the open-source Flydigi community (openflydigi,
OpenVader) and from reading the dock's own firmware — every command in the app
was verified on a real Vader 5 Pro and CD2 before it shipped.

The lighting effects are ports of Space Station's own generators, quirks
included, because a "corrected" port would not match the reference.

## Licence

MIT. Not made by or endorsed by Flydigi. Names are used to say what the devices
are.
