# Profiles: what lives in the pad, and what only looks like it does

The pad stores four profiles in its own flash. Each is an 840-byte blob moved
with the mapping commands (`0xA3` read, `0xA4`/`0xA5` write, `0xA2` apply,
`0xA6` save). A binding written there applies **with no software running**, on
any OS, and survives a replug — which is the whole reason this is worth doing.

## Layout, verified against firmware 5.3.0.4

| Offset | Size | What |
|---|---|---|
| 0 | 1 | version, always 2 |
| 2 | 1 | package count |
| 13 | 96 | key table: 32 entries × 3 bytes `[target, ?, ?]` |
| 109 | 14 | stick curve, 2 × 7 |
| 123 | 14 | trigger curve, 2 × 7 |
| 137 | 8 | gyro → stick |
| 145 | 9 | grip vibration |
| 154 | 31 | trigger motors |
| 185 | 40 | adaptive trigger effects |
| 225 | 1 | **write counter** — advances on every save |
| 230 | 538 | macros |
| 770 | 20 | title, NUL-padded |
| 790 | 24 | stick extra: 9-point bank, circularity, edge |
| 820 | 8 | macro repeat intervals |
| 830 | 10 | gyro response curve |

Byte 225 is **not** a version. It went 139 → 3 across a single save, and byte 226
moved with it. Treating it as a version made the app look like it had corrupted
the profile on the first write; it had not.

## The key table

The shipped defaults, read off this unit:

| Button | Target byte | Means |
|---|---|---|
| M1 | 2 | X |
| M2 | 0 | A |
| M3 | 5 | RB |
| M4 | 4 | LB |
| C | 8 | Start |
| Z | 7 | RT |
| LM | 3 | Y |
| RM | 1 | B |

Those are the user's own remaps (the pad ships with the extra buttons
duplicating face buttons), and they are the only eight mappings this project has
observed. The target values are consistent with an enum in controller order —
A, B, X, Y, LB, RB, LT, RT, Start, Select, … — but anything past Guide is shown
as a number rather than guessed at.

The first 15 entries carry `0xFF` in every shipped profile: those are the
standard buttons, which the firmware maps through its own hardware table and
which this file does not need to touch. `0xFF` also means "do nothing", so a
binding can be erased by writing it.

## What is not modelled

Macros (538 bytes), the curve blocks and the gyro mapping are carried through
untouched on every write — the app keeps the whole blob and only edits the key
table, so nothing is lost by using it. Editing them needs the decoders the
community's `vader5d` has and this version does not.

## Sleep

Command `0x17` sets the auto-sleep period and answers `5a a5 17 01 00 <value>`.
Value 0 keeps the pad awake — verified: 90 seconds idle and still on the bus.
There is no read command that answers on this firmware (the SDK's command 48
goes unanswered), so the app shows what it last wrote.

**A sleeping pad is not on the USB bus at all.** It cannot be woken by a command,
because there is nowhere to send one; a button press is the only way. That is
why "keep awake" exists.
