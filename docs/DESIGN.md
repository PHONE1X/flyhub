# FlyHub — visual and interaction design specification

Status: proposal, ready to implement. Nothing in this document is built yet.
Scope: the Svelte 5 front end (`src/App.svelte`, `src/views/*`, `src/app.css`) and the
window chrome. Backend commands stay as they are unless §10 lists a gap.

The one sentence this design has to earn: **"I can see what works right now, and
nothing pretends."**

---

## 0. Table of contents

1. [Art direction](#1-art-direction)
2. [Layout and navigation](#2-layout-and-navigation)
3. [The state-honesty pattern](#3-the-state-honesty-pattern)
4. [Page-by-page redesign](#4-page-by-page-redesign)
5. [New features](#5-new-features)
6. [Component inventory](#6-component-inventory)
7. [Accessibility and keyboard](#7-accessibility-and-keyboard)
8. [What to delete](#8-what-to-delete)
9. [Implementation order](#9-implementation-order)
10. [Backend requests implied by this design](#10-backend-requests-implied-by-this-design)
11. [Design decisions worth arguing about](#11-design-decisions-worth-arguing-about)

---

## 1. Art direction

### 1.1 The point of view: "bench instrument"

FlyHub is not a website and must stop looking like one. It is a tool that sits next
to a controller and a dock, and it should read like a piece of test equipment that
happens to have a screen:

- **Matte warm-black chassis.** Surfaces are flat, unlit, almost charcoal with a
  touch of warmth (#111110). No purple glow, no radial background, no glass.
- **Silk-screened labelling.** Section labels are small, uppercase, letter-spaced,
  monospaced — the print on a synth faceplate, not a web heading.
- **Machined hairlines.** Panels are separated by 1 px rules, not by drop shadows
  and not by 14 px rounded corners floating on a gradient.
- **One acid lamp.** Exactly one high-voltage colour, acid lime, borrowed from the
  pad's own ring and the dock's green crystal. It marks what is live, engaged or
  primary — nothing else. Everything else is paper-white text, stone-grey
  structure and two signal hues.
- **Numbers are instruments.** Every value is tabular mono, aligned, with the unit
  in a quieter colour. Numbers do not jump around when they change.

Reference points in spirit, not in imitation: a Fluke meter, a Teenage Engineering
faceplate, a modular synth panel, Ableton's density. Not: a SaaS dashboard.

### 1.2 What is wrong with the current look

The current theme is the generic "AI-coded dark app" kit, and that is exactly why it
reads as a cheap web page:

| Current | Why it reads cheap | Replacement |
|---|---|---|
| two radial gradients on `body` | decorative light with no source | flat `--ink-1` |
| `backdrop-filter: blur(12px)` sidebar | glassmorphism, costs GPU | flat fill + 1 px rule |
| `linear-gradient(180deg, #3aaef0, #2b8dd4)` buttons | web-2013 gloss | solid lime, no gradient |
| range track `linear-gradient(90deg, accent, accent-2)` | decoration on a control | 4 px rail + ticks |
| `--radius: 14px` on every card | soft, app-store look | 4–6 px, rules do the work |
| emoji nav icons (🎮 🌀 ⌨ 🎛 🅾 💡 ⚡ 🎚) | platform-dependent, different sizes, toy-like | no icons at all |
| three "stat" cards repeated on every page | filler rhythm | key/value rows inside one panel |
| page-header pill duplicating the sidebar dot | two sources of the same truth | one strip, one truth |
| long prose cards | reads like a README, not an instrument | 1–2 lines + `Details` |
| toasts as the only feedback | vanishes, no history | inline receipt + activity log |

Blue-to-violet is the single most overused pairing on dark UI. Lime is not a taste
choice here: it is the colour the hardware itself emits, it is 13:1 on the panel,
and it cannot be mistaken for the "connected" green that every other app uses.

### 1.3 Colour tokens

All values are final. Contrast is measured against the surface named.

| Token | Hex | Use | Contrast |
|---|---|---|---|
| `--ink-0` | `#0C0C0B` | wells: meter tracks, crop stage, code blocks | — |
| `--ink-1` | `#111110` | app background | — |
| `--ink-2` | `#171715` | panel / card | — |
| `--ink-3` | `#1E1E1B` | raised: inputs, secondary buttons, hover | — |
| `--ink-4` | `#262622` | pressed, selected row, segmented active | — |
| `--rule-1` | `#2E2E29` | hairline separator (1 px, non-text) | — |
| `--rule-2` | `#3A3A33` | strong rule, panel edge, hover | — |
| `--txt-1` | `#F3F1E9` | primary text, headings, values | 15.9:1 on ink-2 |
| `--txt-2` | `#B4B1A5` | secondary text, hints | 8.4:1 on ink-2 |
| `--txt-3` | `#8C897C` | labels, units, slot codes | 5.1:1 on ink-2 |
| `--txt-4` | `#6E6B60` | **non-text only**: field borders (clears 1.4.11), tick marks, LED-grid overlay | 3.4:1 on ink-2 |
| `--lime` | `#C8F04A` | live, engaged, primary action | 13.7:1 on ink-2 |
| `--lime-dim` | `#93AF3B` | primary hover / pressed | — |
| `--on-lime` | `#121211` | text on lime | 14.3:1 |
| `--amber` | `#E9B45C` | degraded: works, but limited | 9.5:1 |
| `--clay` | `#EF6E5F` | blocked, failed, destructive | 6.0:1 |
| `--stone` | `#8C897C` | unknown, unavailable-by-design, asleep | 5.1:1 |

Rules of use:

- **One lamp per view.** At most one lime-*filled* element in a viewport: the
  primary action, and it may be up to 40 px tall. Everything else lime is a dot
  ≤ 8 px, a 2 px bar, a 1 px border, or text. Two primaries means the page has none.
- **Lime never fills a panel, a row, or a background.** It fills exactly one
  control per view; the dock preview is the only other place it may appear, and
  only because the hardware emits it.
- **Never encode state by colour alone** — always pair with a glyph and a word
  (§3.2).
- Destructive confirmation is the only place clay fills an area.
- Do not tint panels with lime. Selection is `--ink-4` plus a 2 px lime bar.

```css
:root {
  --ink-0:#0C0C0B; --ink-1:#111110; --ink-2:#171715;
  --ink-3:#1E1E1B; --ink-4:#262622;
  --rule-1:#2E2E29; --rule-2:#3A3A33;
  --txt-1:#F3F1E9; --txt-2:#B4B1A5; --txt-3:#8C897C; --txt-4:#6E6B60;
  --lime:#C8F04A; --lime-dim:#93AF3B; --on-lime:#121211;
  --amber:#E9B45C; --clay:#EF6E5F; --stone:#8C897C;
}
```

No other hue is allowed. The dock preview and user images are the only uncontrolled
colour on screen, and they are always inside a bordered well so they read as
"content", not as chrome.

### 1.4 Type

Stack (works with zero downloads on Linux and Windows, plus a bundled upgrade):

```
--ui:   "Inter Tight", "Inter", "Segoe UI Variable Text", "Segoe UI",
        "Noto Sans", "DejaVu Sans", system-ui, sans-serif;
--mono: "JetBrains Mono", "Cascadia Mono", "Consolas",
        "DejaVu Sans Mono", ui-monospace, monospace;
```

Bundle `Inter Tight` (or `Instrument Sans`) and `JetBrains Mono` as woff2 under
`static/fonts/`, **latin + cyrillic subsets** (Russian is a first-class language),
`font-display: swap`. The CSP already allows `default-src 'self'`. The Nerd Font
build of JetBrains Mono on the dev machine must not be referenced by name — it
resolves differently than the vanilla family on Windows.

Scale. `--mono` for every number, unit, slot code, key cap and group label.

| Role | px / line | Weight | Tracking | Family |
|---|---|---|---|---|
| Readout (battery, counters) | 32 / 34 | 500 | -0.01em | mono, tabular |
| Page title H1 | 22 / 28 | 600 | -0.01em | ui |
| Panel title H2 | 15 / 20 | 600 | 0 | ui |
| Body | 13.5 / 20 | 450 | 0 | ui |
| Small / hint | 12.5 / 18 | 450 | 0 | ui |
| Group label | 11 / 14 | 600 | 0.08em, uppercase | mono |
| Slot code | 10 / 12 | 500 | 0.06em, uppercase | mono |
| Button | 13 / 16 | 550 | 0.01em | ui |
| Code / keycap | 12 / 16 | 450 | 0 | mono |

Rules:

- `font-variant-numeric: tabular-nums` globally on `--mono`.
- Minimum sizes: **11 px for anything read as text**, 10 px only for slot codes and
  tags (3–8 characters, never a sentence). Nothing else goes below 11 px.
- Never all-caps for body text — only for 3–12 character labels.
- Numbers carry their unit in `--txt-3` at 0.85em: `4/5`, `70 %`, `120 Hz`.
- Line length in prose ≤ 72 ch; hints ≤ 52 ch.
- Russian strings run 15–30 % longer: no fixed-width labels, no `nowrap` on reasons.

### 1.5 Spacing and grid

4 px base. Use only these: `4 8 12 16 20 24 32 40 56`.

- Window content: 28 px side padding, 24 px top, 40 px bottom.
- Panel padding: 16 px sides, 14 px top/bottom.
- Row height: 44 px minimum (36 px for dense key/value rows).
- Gap between panels: 12 px; inside a panel: 12 px; label→control: 8 px.
- Content width at the default window is **968 px** (1240 − 216 rail − 2 × 28 padding).
  Multi-column blocks use that budget exactly, never "about half".
- The dock and triggers pages split **512 + 12 + 444 = 968**.
- Collapse to one column when the main pane is narrower than **860 px** (window
  below ~1136), measured with a container query on `.main`, not a viewport media
  query — the rail width is part of the arithmetic.

### 1.6 Radii

| Token | px | Use |
|---|---|---|
| `--r-0` | 0 | rules, meter tracks, crop frame corners |
| `--r-1` | 2 | tags, keycaps, tiny chips |
| `--r-2` | 4 | buttons, inputs, toggles, panels |
| `--r-pill` | 999 | status dots and `StatusPill` only — never buttons |

Panels are 4 px, not 14. Sharp corners plus hairlines are what stop the "card
carousel" feel.

### 1.7 Elevation

Four depths, and the two overlay ones are the only places a shadow is allowed:

| Level | Look | Use |
|---|---|---|
| `well` | `--ink-0`, `inset 0 1px 2px rgba(0,0,0,.55)`, border `--rule-1` | meter tracks, crop stage, preview background, code |
| `panel` | `--ink-2`, 1 px `--rule-1`, `inset 0 1px 0 rgba(255,255,255,.035)` (milled top edge) | every card |
| `float` | `--ink-2`, `0 12px 32px rgba(0,0,0,.6)`, `0 0 0 1px var(--rule-2)` | menus, popovers, receipts pinned |
| `modal` | `--ink-2`, `0 24px 64px rgba(0,0,0,.72)`, scrim `rgba(8,8,7,.72)` | wizard, confirm, picture crop |

Nothing on the *content* plane casts a shadow; depth there comes from the fill step
(`ink-1 → ink-2 → ink-3`) and from rules. No `backdrop-filter` anywhere. No glow
except the LED preview, where the glow is the subject being depicted.

### 1.8 Motion

| Token | Value | Use |
|---|---|---|
| `--d-1` | 80 ms | hover, press, focus |
| `--d-2` | 140 ms | toggle, pill, checkbox, row expand |
| `--d-3` | 220 ms | panel reveal, sheet in/out |
| `--d-4` | 400 ms | wizard step, page cross-fade (opacity only) |
| `--e-out` | `cubic-bezier(.2,0,0,1)` | entrances, value changes |
| `--e-in` | `cubic-bezier(.4,0,1,1)` | exits |

- No spring, no bounce, no scale above 1.02.
- Nothing loops in the chrome. The only continuous animation is the dock preview,
  and that is data.
- `prefers-reduced-motion: reduce` → all durations 0 ms, preview renders a static
  frame and shows a `Play` button with the label "animation paused: reduced motion".
- A pending write pulses the status dot at 1.2 s; that is the only repeating
  chrome animation, and it stops on settle.

### 1.9 Signature details (do these, they carry the identity)

1. **Slot codes.** Every panel header ends with a mono code in `--txt-3`:
   `PAD-01`, `DCK-LGT`, `TRG-SHP`, `SYS-DIA`. It makes the app feel labelled, and
   it gives support conversations a name for a region. (`--txt-3`, not `--txt-4`:
   10 px text still needs 4.5:1, and `--txt-4` is a border token.)
2. **Hairline header band.** Panels have a 36 px header row separated by a 1 px
   rule, title left, state/code right. No floating titles.
3. **Tick-marked sliders.** Minor tick every 10 %, a 2 px major tick at the default
   value, in `--txt-4`. This is both instrument-like and genuinely useful: you can
   see where "factory" is.
4. **Keycaps.** Button names render as 22 px-tall keycaps (`--ink-3`, 1 px
   `--rule-2`, 2 px radius, mono 11 px). Instantly reads as a mapping table.
5. **Milled top edge.** The 1 px inset highlight at the top of every panel. It is
   the difference between a plastic panel and a JPEG.

### 1.10 Imagery and icons

- **No icon font, no emoji.** Navigation is text only (§2.3). Where an icon is
  unavoidable (close, chevron, external, warning), inline SVG at 16 px,
  1.5 px stroke, `currentColor`, 24 px grid.
- Device art: hand-authored SVG line drawings of the Vader 5 and the CD2, stroke
  `--rule-2` 1.5 px, fill none, with functional parts filled: battery cells, the
  ring arc, the wedge LEDs. They are diagrams, not illustrations. No gradients, no
  drop shadows, no 3D.
- The only raster content permitted: a user's dock picture, inside the crop stage
  and the preview well.

---

## 2. Layout and navigation

### 2.1 Window

| Property | Value |
|---|---|
| Default | 1240 × 880 |
| Minimum | 1024 × 720 (up from 900 × 620 — the dock page cannot work smaller) |
| Chrome | system title bar kept; no custom drag region |
| Scroll | one scroll container (main pane) only. `body` stays `overflow: hidden`. |

`tauri.conf.json` currently says 1040 × 760. Change it to 1240 × 880 / 1024 × 720.

### 2.2 The shell

Three fixed bands. Numbers, not vibes:

```
┌────────────────────────────────────────────────────────────────────────┐
│ DEVICE STRIP                                      56 px, sticky, full   │
├────────────────┬───────────────────────────────────────────────────────┤
│ RAIL 216 px    │ MAIN  the only scroll container                        │
│ group labels   │ page header (eyebrow / H1 / one lede / one primary)     │
│ 30 px items    │                                                        │
│ footer         │ panels, 12 px gaps, 968 px content at 1240 window      │
└────────────────┴───────────────────────────────────────────────────────┘
```

The rail's right border and the strip's left brand cell share the same x = 216
line, and the page header starts on the same baseline in every view. That single
alignment is what makes the shell look drawn rather than assembled.

What sits where:

- **Strip**: brand + version (216 px cell) · pad cell · dock cell · engine pill,
  language, gear (right cluster). Anatomy in §2.4.
- **Rail**: `Status` on its own at the top, then `PAD`, `DOCK`, `THIS PC` groups
  (§2.3), then `Setup guide` pinned to the bottom.
- **Main**: one `PageHeader`, then panels. On Dock → Lighting and Triggers the body
  is a 512 + 12 + 444 split (§1.5). Nothing else in the app scrolls.
- **Dock → Lighting at a glance** (the densest page, so it sets the standard):
  left the live preview wedge + staging chip, right the `Source` switcher
  (effect / picture / cat / clock), effect tiles, brightness, speed, colours, the
  spark switch with `Compare`, and one `Send to dock` at the bottom of that column
  as well as in the header.

### 2.3 Navigation groups

The nine equal buttons become three groups that mirror **where a setting actually
lives**, which is the mental model the user is missing.

- **PAD** — anything stored in the controller or read from it.
- **DOCK** — anything stored in the CD2 or drawn on it.
- **THIS PC** — software running on the machine: remapping, the trigger engine,
  drivers, settings.

This is not decorative taxonomy: it is the same axis as the `ON PAD / ON DOCK /
THIS PC` provenance tags (§3.5), so navigation and control labels teach each other.

| Group | Items | Notes |
|---|---|---|
| *(ungrouped)* | Status | above the first label; the home page |
| **PAD** | Controller · Buttons · Profiles · Ring light · Gyroscope | Gyroscope always carries an `UNAVAILABLE` tag |
| **DOCK** | Lighting · Behaviour | picture upload lives inside Lighting as a source |
| **THIS PC** | Triggers · Diagnostics · Settings | Rumble lab folds into Triggers, engine status into Diagnostics |

Eleven items, three groups, and **no group longer than five**. The flat list of nine
equal buttons was the problem: it gave `Gyroscope` — a page that can never do
anything — the same weight as `Controller`. Grouping by where a setting lives also
means the rail names a thing the user can verify: a control tagged `ON PAD` will
still work after a reinstall, one tagged `THIS PC` will not, and the nav tells them
which group to look in first.

`Status` sits above the first group label with no group of its own: it reports on
both devices *and* the PC, so filing it under PAD would be a lie.

Rail spec:

- Group label: mono 11 px, 600, 0.08em, `--txt-3`, 24 px top margin, 8 px bottom.
  The first group starts 12 px under the brand.
- Item: 30 px tall, 10 px vertical padding, 10 px left padding, 13.5 px text,
  `--txt-2`. Hover: `--ink-3`, `--txt-1`, 80 ms.
- Active: `--ink-4`, `--txt-1`, plus a **2 px lime bar on the left edge, inset 8 px
  from the top and bottom** (not a full-height bar, not a coloured text).
- A trailing tag on an item is mono 10 px, uppercase, `--stone`, 1 px `--rule-2`,
  2 px radius: `UNAVAILABLE`, `OFF`, `2` (badge for unread fix count).
- Footer: `Setup guide`, version in mono 10 px `--txt-3`. Language switch moves to the
  strip (it is a global, not a nav item).
- No icons. The current emoji render at different sizes and weights on
  WebKitGTK vs WebView2 and are the loudest "web page" tell.

Brand block: `F` mark 22 × 22, lime on ink, 4 px radius, mono 700 13 px; wordmark
`FLYHUB` 13 px 600 tracking 0.1em; version mono 10 px `--txt-3` below. Do not use
a gradient mark.

### 2.4 Device strip (persistent status)

Height 56. Grid: `216px 1fr 1fr auto`. Bottom rule. `position: sticky; top: 0; z-index: 20`.

**Left cell (216 px)** — matches the rail width. Brand + version.

**PAD cell** — a button that navigates to Status:

```
●  VADER 5 PRO   ▮▮▮▮▯ 4/5  ·  P2   hidraw3
```

- Dot: 7 px. `--lime` filled = live; `--stone` hollow = asleep/absent;
  `--amber` half = connected but degraded (e.g. XInput not asserted);
  `--clay` = error. Always followed by a word.
- Battery: **five 6 × 10 px cells** plus a socket glyph when charging, because the
  pad reports a 0–5 nibble where 6 means "charging" — six *states*, five steps of
  charge. Today `Pad.svelte` renders `` `${battery}/6 · ~${percent}%` ``, which mixes
  a six-denominator with a percentage derived from a five-denominator
  (`percent = min(battery,5) × 100 / 5`): `4/6 · ~80 %` states two different
  fractions for one reading. Pick the step count, drop the percentage — a six-step
  reading presented to one decimal is invented precision.
  Charging: the cells fill left-to-right with a 1.2 s lime sweep and the word
  `CHARGING` replaces the count. `0/5` is a real state and must look alarming, not
  empty-because-unknown.
- Profile: `P2` plus the slot title if one is read, max 14 ch.
- Device path in mono 10 px `--txt-3`, hidden below 1100 px.
- Asleep: `VADER 5 PRO · ASLEEP` in `--stone`, sub-line "press any button".
  The cell stays clickable and opens Status, which explains waking.

**DOCK cell** — same anatomy:

```
●  CD2   CHARGING · PULSE   1.0.0.9
```

- State word is derived from `dock_status`: `CHARGING` (lime), `IDLE` (stone),
  `FULL` (lime, hollow cell), `NOT FOUND` (clay, hollow).
- Effect name only when known, from `dock_lighting.config.mode_name`, title-cased.
- `picture` and `cat` show as `PICTURE` and `CAT`, not as the last generated mode.

**Right cluster**:

- Engine pill: `ENGINE` + dot + state (`RUNNING` / `STOPPED`). Click → Triggers.
  Never hidden: if triggers are off by user choice, show `ENGINE · OFF` in stone.
- Language: `RU` / `EN`, 28 × 24, ghost button.
- Gear: 24 × 24, ghost, → Settings.

Behaviour:

- Strip is a live region (`aria-live="polite"`, debounced 500 ms) so a disconnect is
  announced once, not on every poll.
- State comes from Tauri events, not only the 4 s poll. Target: a visible change
  within 500 ms. Keep the poll as a fallback at 3 s.
- Hovering a cell raises `--ink-3` and shows a 1-line "what now" under the cursor
  in the tooltip: "Dock not connected — plug the CD2 into USB".
- The strip never shows an error stack. Errors go to Diagnostics; the strip shows
  the consequence.

### 2.5 Page header

Every page starts with the same 3-line block, 12 px under the strip:

```
DOCK / LIGHTING                     ← eyebrow: mono 10 px, --txt-3, uppercase
Lighting                            ← H1 22/28 600
What the dock draws, before you send it.          ← 1 line, --txt-2, max 64 ch
                                                        [ primary action → ]
```

- Eyebrow comes from the nav group + page, so the user always knows where they are.
- The right slot holds **at most one** primary action. If the page has none (Status,
  Diagnostics), it is empty — do not fill it with a status pill. The strip already
  owns status.
- No page repeats the connection pill. That duplication is the main reason the app
  currently looks like it has two status systems that disagree.

### 2.6 Density and zoom

- Two-column blocks collapse to one column when the main pane is under 860 px
  (container query on `.main`, see §1.5).
- Nothing is fixed-height except the strip (56), rail items (30) and the preview
  well. Text blocks grow with translation.
- At 200 % OS scaling the layout must remain one column with no horizontal scroll;
  the wedge preview becomes 100 % width and the controls stack under it.
- Scrollbars: 10 px, thumb `--rule-2`, transparent track, visible on hover only.

---

## 3. The state-honesty pattern

### 3.1 The problem being solved

"I don't understand what works and what doesn't" is not a copy problem, it is a
data-model problem. Today a control is either there or greyed out, with no reason,
and the reason lives in prose three cards away. The trigger test button is the
canonical bug:

```svelte
<button class="btn disabled={busy}" onclick={() => testTriggers(90)}>
```

`class="btn disabled={busy}"` sets a class literally named `disabled={busy}`. It
never disables, never looks disabled, and when the engine is stopped it does
nothing except fire a toast the user may not see. That class of bug must become
structurally impossible.

The same class of "silently does nothing" is worth naming once, because it recurs:
a control that is *presented as active* but whose effect cannot land. Three live
examples found while writing this spec are listed in §4.3 (binding default `M1`),
§4.5 (`led_count ?? 12`) and §5.3 (two writers on one hidraw node). The rule that
kills the whole family: **every write path must be able to produce a visible,
control-specific result, and if it cannot, the control is not rendered as usable.**

### 3.2 The model

Every interactive control resolves a `Gate` before it renders:

```ts
export type GateState =
  | "ready"        // will work now
  | "degraded"     // works, with a caveat the user should know
  | "blocked"      // cannot work; reason required
  | "unknown"      // still probing; reason optional
  | "busy"         // in flight; shows progress
  | "unsupported"; // cannot work on this hardware or OS, ever

export type Gate = {
  state: GateState;
  scope: "pad" | "dock" | "engine" | "permission" | "app";
  why?: string;                                    // shown, never only a tooltip
  fix?: { label: string; run: () => void | Promise<void> } | null;
};
```

Resolution order when several apply:

`unsupported` > `blocked` > `degraded` > `busy` > `unknown` > `ready`.
Display the **most actionable** blocked scope, not the first one found: "needs dock"
beats "needs pad" on the dock page.

One resolver, one place. Svelte 5 makes this a `$derived` object, not a set of
functions — a plain function would not re-run when the device state changes:

```ts
// lib/gates.svelte.ts
class DeviceState {
  raw = $state({
    pad:    { online: false, status: null as PadStatus | null, asleep: false },
    dock:   { online: false, info: null as DockInfo | null },
    engine: { running: false, sourceOk: false },
    perms:  { uinput: true, service: true },
  });

  pad    = $derived.by(() => gatePad(this.raw.pad));
  dock   = $derived.by(() => gateDock(this.raw.dock));
  engine = $derived.by(() => gateEngine(this.raw.engine));
  perms  = $derived.by(() => gatePerms(this.raw.perms));
}

export const gates = new DeviceState();   // singleton, imported by the strip and the pages
```

Pages use `gates.dock.state === "blocked"` and pass `gates.dock` into `<Gated>`.
There is exactly one instance, so the strip cannot disagree with the page.

### 3.3 Visual grammar

| State | Dot | Panel treatment | Control | Word |
|---|---|---|---|---|
| `ready` | ● lime filled | nothing | normal | "ready" (usually omitted) |
| `degraded` | ▲ amber | 1 px amber left edge on the panel | normal + amber hint line | reason |
| `blocked` | ■ clay | 1 px clay left edge + `GateBanner` | `aria-disabled`, opacity .55, no hover, cursor `not-allowed` | reason |
| `unknown` | ◌ stone hollow | none | normal, dimmed 15 % | "checking…" |
| `busy` | ● pulsing | none | spinner in the button, label is a verb + elapsed | "sending… 1.4 s" |
| `unsupported` | ◌ stone | dashed 1 px border on the panel | not rendered as a control at all | "not available on this firmware" |

Glyph plus shape plus colour, so red/green colour blindness never removes the
distinction. The dot is 7 px; the glyph may be dropped inline where space is tight
but never the word.

The `blocked` row above says "no hover", and §3.4 says the control stays reachable.
Both are true and they are not in conflict: **no hover *affordance*** (no background
change, no cursor pointer, no pressed state — the control must not look clickable),
but the element stays in the tab order and shows its reason on focus *and* on hover
(one tooltip-style `title` is not enough; the reason is permanent inline text).

### 3.4 `Gated` and `GateBanner`

`Gated` wraps a single control:

```svelte
<Gated gate={gates.dock} label={t("dock.send")}>
  <Button variant="primary" onclick={send}>{t("dock.send")}</Button>
</Gated>
```

Render contract:

1. If `ready` — renders children unchanged.
2. Otherwise renders a wrapper `div.gated[data-gate]` containing the control plus a
   `p.gate-why` **below** it (12.5 px, `--txt-2`, glyph prefix), and when `fix`
   exists, a link-button stuck to it: `Start the engine →`.
3. The control gets `aria-disabled="true"`, `aria-describedby="<why-id>"`, and stays
   **focusable and hoverable** (`tabindex="0"`, click intercepted, not
   `pointer-events: none`). Keyboard users must be able to reach the reason.
4. Never remove the control from the layout. A missing button is a new mystery; a
   disabled one with a reason is information.
5. `busy` keeps the control enabled-looking but inert, and puts live progress in the
   label. Long writes (dock uploads, profile flash) get a determinate bar.

`GateBanner` goes once at the top of a panel when **all** controls in it share a
blocked scope. Format:

```
■  Dock not connected — plug the CD2 into USB.        [ Re-scan ]  [ Details ]
```

Rules: one banner per panel, maximum two scopes named, one fix action, and a
`Details` link to Diagnostics. No banner repeats a reason that rows already carry.

### 3.5 Provenance tags

Every stored value says where it lives, as a mono 10 px uppercase tag after the
row label:

| Tag | Meaning | Colour |
|---|---|---|
| `ON PAD` | written to the controller's flash | `--txt-3` on `--ink-3` |
| `ON DOCK` | written to the CD2 | same |
| `THIS PC` | a setting in the app's own store | same |
| `LIVE` | read from hardware, changes by itself | `--lime` text, no fill |
| `NOT STORED` | derived or transient | `--stone` |

This single tag answers most of "does this survive a reinstall / does this work on
my console". Example: the Buttons page is entirely `THIS PC`; the Profiles page is
entirely `ON PAD`; the dock switches are `ON DOCK`. That contrast in one sentence is
worth more than the current three explanatory cards.

### 3.6 Write lifecycle

No optimistic toggles. Every write is:

```
idle → pending (control held) → read-back → confirmed | rolled-back
```

- **pending**: the control keeps its *old* visual value, gains a 1 px lime outline
  and a spinning dot; it is inert. Duration is real (the dock read-back takes what
  it takes).
- **confirmed**: value flips, a `Receipt` line replaces the hint for 8 s:
  `Written to dock · 50 frames · 487 packets · verified`. Read the frame count back
  from the config; do not echo what was sent.
- **rolled-back**: value snaps back, `Receipt` turns clay:
  `Dock kept the old effect — read-back disagreed`, with `Retry` and `Details`.

A write longer than 400 ms shows a progress bar. Today the backend emits only
`dock-upload-start` and `dock-upload-done`, so with no backend change the bar is
**indeterminate** and the label must show only a real elapsed timer. Emit progress
per packet from `write_led_config` (it already loops over `packs`) and the bar
becomes determinate. Until then never print a packet number mid-flight and never
fake a percentage — both are the exact dishonesty this spec exists to remove.

### 3.7 Where reasons live

Three levels, used deliberately:

1. **Inline** (`Gated`): one control, one reason, fix attached.
2. **Panel** (`GateBanner`): every control in the panel shares the block.
3. **Diagnostics**: full truth — subsystem table, driver versions, log tail, device
   paths. Never put a stack trace on a working page; put a link to it.

Copy rules:

- Pattern: **`<what is missing> — <the one action that fixes it>.`**
- Under 64 characters for strip and row hints, under 90 for banners.
- Say the consequence, not the mechanism: "Pad asleep — press any button on the
  controller", not "hid_open failed: ENOENT".
- Never blame the user. Never say "something went wrong".
- Localise every reason. The `why` string is an i18n key, not literal text.

Canonical reason strings (both languages, exact):

| Scope | EN | RU |
|---|---|---|
| pad asleep | `Pad asleep — press any button on the controller.` | `Геймпад спит — нажмите любую кнопку на нём.` |
| pad absent | `Controller not found — connect it by USB or 2.4G.` | `Геймпад не найден — подключите по USB или 2.4G.` |
| dock absent | `Dock not connected — plug the CD2 into USB.` | `Док не подключён — подключите CD2 по USB.` |
| engine stopped | `Trigger engine is stopped — start it here.` | `Движок триггеров остановлен — запустите здесь.` |
| engine no source | `Engine runs but sees no rumble — check the driver.` | `Движок работает, но не видит вибрацию — проверьте драйвер.` |
| uinput | `Needs /dev/uinput for keyboard output — open the fix.` | `Нужен /dev/uinput для вывода клавиш — открыть исправление.` |
| gyro | `Not available on this firmware — see why.` | `Недоступно на этой прошивке — почему.` |
| dock frame cap | `This GIF is 340 frames; the dock takes 200.` | `В GIF 340 кадров; док принимает 200.` |
| dock frame cap RU short | `Reduce to 15 fps — 150 frames fit.` | `Снизить до 15 к/с — 150 кадров влезают.` |
| binding target unreadable | `M1 never reaches this PC — bind it in Profiles.` | `M1 не доходит до ПК — настраивается в профилях.` |
| ring read failed | `Couldn't read the ring — reconnect the pad.` | `Не удалось прочитать подсветку — переподключите геймпад.` |

### 3.8 Status page as the answer to the complaint

The new Status page (§4.1) contains a **capability matrix** — one row per
subsystem, four columns: what it is, where it lives, whether it works now, and the
fix. This is the artefact the user is asking for. It is generated from the same
`Gate` resolvers, so it can never disagree with the controls.

---

## 4. Page-by-page redesign

Each page: what is above the fold at 1240 × 880, what collapses, what goes.

### 4.1 Status (new — the home page)

**Primary:** none. This page is a readout. The only accented element is the lamp on
the first row that needs attention.

**Above the fold**

1. Two device tiles side by side (each 476 × 148): pad left, dock right. Line-art
   SVG, name, firmware, battery as five cells, active profile, last seen. Each tile
   is a button → its main page. If a device is absent, the tile is `--stone` with
   one instruction line and a `Re-scan` link.
2. **Capability matrix** — the centrepiece. Rows: XInput mode, Buttons remap,
   Profile read, Profile write, Ring light, Gyroscope, Trigger engine, Dock
   switches, Dock lighting, Picture upload. Columns: `SUBSYSTEM · LIVES IN · NOW ·
   FIX`. `NOW` is the status word with a dot; `FIX` is a link-button or `—`.
   Sorted: blocked first, then degraded, then ready, then unsupported.
3. Quick actions, three at most, chosen by state: `Wake the pad`, `Start the
   engine`, `Send a test pulse`. Never show an action that is already satisfied.

**Advanced / collapsed**

- Activity log: last 20 writes with time, target (`PAD`/`DOCK`/`PC`), result and
  duration. This replaces toast-only feedback. Each row links to the page.
- Backup: "Last backup 7 Dec 14:02 · 4 profiles · 41 writes. [Back up now] [Restore]".

**Remove:** the three-stat-grid rhythm, the duplicated connection pills.

**Data:** `devices`, `pad_status`, `dock_info`, `dock_lighting`, `triggers_stats`,
`profiles_summary`, plus a new `app_activity` log (front-end store is fine).

### 4.2 Controller

**Primary:** context-dependent — `Wake the pad` when asleep, `Re-assert XInput` when
degraded, otherwise nothing (the page is a readout and that is correct).

**Above the fold**

- Hero row: pad line-art (left, 280 px), readouts (right): battery as five cells with
  the word `4/5` and `CHARGING`/`DISCHARGING`, firmware, mode, transport. Readouts
  are key/value rows, not cards.
- **Input mode** row: `XInput · asserted 2 s ago` with a lime dot, plus `Re-assert`
  as a secondary button and a `Why` disclosure. The current essay becomes: *"Steam
  and reWASD take the pad if it leaves XInput mode. FlyHub asserts it on connect."*
- **Sleep**: `Sleep after 30 min` with a select (5 / 10 / 30 / never) and the
  consequence line "A sleeping pad leaves USB entirely; only a button press wakes
  it." `Keep awake` is a first-class choice, not a button pair.

**Advanced (collapsed)**

- Sleep internals, transport path, report rate, protocol id, `hidraw` node.
- `What the four motors are` moves to Triggers as an annotated diagram.

**Remove:** the three `stat` cards; the "Input mode" essay; the "four motors" card.

**Data:** `pad_status`, `pad_assert_xinput`, `pad_sleep_get/set`.

### 4.3 Buttons (host-side remap)

**Primary:** `Add binding` — and only when remapping is on; when off, the primary is
`Turn remapping on`.

**Above the fold**

- One-line cross-link banner, always visible because it explains the limit before
  the user hits it: *"M1–M4, C, Z, LM, RM, O never reach the system — remap them in
  Profiles, where they live in the pad."* With `Open Profiles →`.
- **Bindings table** (the current page puts this dead last):
  `BUTTON · DOES · CONDITION · WHERE · ✕`
  - `BUTTON` is a keycap; `DOES` is a chip (`F1`, `Ctrl+Shift+S`, `Play / pause`,
    `Left click`); `CONDITION` is `always` or `while LB`; `WHERE` is `THIS PC`
    (the tag component from §3.5 — the column exists to make the fourth row below
    impossible to forget).
  - Row hover reveals `Edit` and `Remove` (Remove is clay text, no fill).
  - Empty state: one sentence + `Add the first binding`.
- **New / edit binding** opens as an inline expanding row at the top of the table,
  not a separate card below. Fields: button (select or `Learn`), action kind
  (segmented), action value, condition. `Learn` enters a 10 s recording state:
  "Press a button on the pad… Esc to cancel", keycap shows the captured name.

**Advanced**

- `Linux: /dev/uinput` row with a state dot and an inline `Fix` link (opens the
  exact `usermod` command with copy button). On Windows: `SendInput — no setup`.
- Layered bindings explanation (one sentence under the condition field).

**Bugs to fix while redesigning** (both produce a binder that appears to work and
fires nothing):

1. `draft` defaults to `button: "M1"`, and **`M1` is not in the `buttons` list** —
   so the `<select>` renders with no option selected, `draft.button` stays `"M1"`,
   and the first binding the user adds is for a button the evdev reader can never
   report. The default must be the first entry of the same array that populates the
   select, and the array must come from `remap_buttons` (which returns 25 labels)
   filtered against what the platform can actually read — not a hand-written list.
2. `remap_buttons` exposes `C, Z, M1–M4, LM, RM, O`, and the platform reader
   (`input/linux.rs`) documents that it cannot see any of them. The command and the
   reader disagree, so the UI can offer a target that silently produces nothing.
   Filter the list by capability, and tag the excluded ones `ON PAD`.

**Remove:** three prose cards ("What this can bind", "How it reads the pad", "Linux
permission") and the misleading "seven bindable buttons" paragraph — the `buttons`
array in the view has **17** entries (A/B/X/Y, LB/RB, Start/Select/Guide, both
sticks, four D-pad directions, LT/RT), so the copy contradicts the control it sits
above. Replace with the cross-link banner plus Diagnostics rows.

**Data:** `remap_get/set`, `remap_buttons`, new event `pad://button` for Learn.

### 4.4 Profiles (on-pad remap)

**Primary:** `Write to pad` — enabled only when the draft differs from flash.

**Above the fold**

- Four slot cards in a row (each 233 × 92, 3 gaps × 12 = 36 → 968 exactly): slot
  letter, title (editable inline), `9 buttons remapped`, `live` marker on the
  active one, `writes: 41` in mono. Selecting a card loads it below; it does
  **not** make it active.
- Dirty bar, directly under the cards when `dirty > 0`:
  `3 changes not written` + `Write (3)` + `Discard`. When clean:
  `In sync with the pad · read 2 min ago` + `Re-read`.
- Mapping grid: nine rows, `M1 … M4, C, Z, LM, RM, O`, each a keycap plus a target
  select. Two columns of 5 + 4 above 860 px. A small pad diagram (120 px) sits left
  with the nine hotspots; hovering a row highlights the hotspot.

**Advanced**

- `Make this slot active` (secondary — switching the live slot is rare and
  disruptive, so it belongs one level down).
- Sleep settings live on Controller, not here. One owner per setting; link, don't
  duplicate. (`Pad.svelte` and `Profiles.svelte` both expose keep-awake today.)
- Raw blob hex viewer, `Export JSON`, `Import JSON`, write counter with the honest
  note "flash has a finite write budget; the counter is a count, not a limit".
- Backup restore.

**Remove:** the "Why this is the good kind of remapping" card → one line under H1:
*"Written into the controller's flash: works with no software, on any OS."*
The `Sleep` card moves to Controller.

**Data:** `profiles_read/summary`, `profile_write`, `profile_active`,
`profile_apply`, `profile_keys`, `pad_sleep_get/set`; new `profile_export/import`.

### 4.5 Ring light

**Primary:** `Turn the ring off` — because that is the request behind the request.
It is the one lime button on this page, and it is honest: the ring goes dark and the
low-charge blink goes with it.

**Above the fold**

- Ring preview: **10-LED** circle (the pad's frame is 10 LEDs — see the bug note
  below), 160 px, in an `--ink-0` well, showing the stored frames playing at their
  loop time. Under it: `currently: 1 frame · brightness 50 · loop 0–0`. Read all
  four numbers from `padled_get`; the current page prints the raw `mode` byte as a
  bare integer (`Mode 3`), which tells the user nothing.
- Big switch row: `Ring light` + `On / Off` + the consequence line.
- Colour row: swatch grid of 8 presets — `lime`, `cyan`, `blue`, `violet`, `amber`,
  `clay`, `paper`, `warm white` — plus a custom picker. Brightness slider with ticks.
  Presets are the *user's* colour choices for hardware, so they are exempt from the
  no-other-hue rule; the swatches are content, not chrome.
- **Low-charge blink** as a state row, not an essay:
  `Low-charge blink · controlled by the pad · cannot be disabled` with `Why` →
  sheet: two paragraphs, the two honest options as radio cards:
  `◉ Ring off (blink silenced)` / `○ Ring on (blink stays)`.

**Bug to fix while redesigning:** `PadLight.svelte` line 57 falls back to
`led_count ?? 12`, but the backend's `DEFAULT_LEDS_PER_FRAME` is **10**
(`proto/padled.rs`). When `padled_get` fails, the page silently writes a 12-LED
frame to a 10-LED ring. Take the count from the read, and disable the write with a
reason when the read failed — never fall back to a guessed hardware constant.

**Advanced**

- `Read current`, frame filmstrip (each frame as a 10-dot strip, one strip per
  stored frame), loop range, grip sync, click feedback, raw registers.

**Remove:** the three long cards and the apology paragraph. Keep the honesty, cut it
to 40 words.

### 4.6 Gyroscope

**Primary:** none. This page's job is to explain a hard no and to keep the evidence.

**Above the fold**

- A verdict panel, 3 rows, no prose:
  `Sensor · works · 375 reports/s measured` (lime dot)
  `Access · blocked · vendor channel kills XInput` (clay)
  `Shipped · no · needs a kernel driver` (stone)
- One sentence: *"The gyro works; getting to it switches the pad into a mode where
  it stops being a controller."*
- `What it would take` — two options as compact cards: `vader5d kernel driver
  (Linux)`, `vendor-format reversal (Windows)`. This is the actionable part and it
  is currently buried third.

**Advanced (collapsed)**

- **Evidence, not a live meter.** `motion_status` returns
  `Live { held, last_action }` — there are **no gyro samples in the payload**, yet
  `Motion.svelte` declares `live.live.input.sample` and derives `gyro`, `accel` and
  `dps` from it. Those three are `undefined → [0,0,0]` and, tellingly, are **never
  rendered**: they are computed and thrown away. So the page currently claims
  nothing false about live data, but it also proves nothing. Do not build an IMU
  meter on that field. Two honest options, in order:
  1. **Ship the measurements** as a small table: 375 reports/s, 1 g on the vertical
     axis flat, the raw-mode experiment and its failure date. Add a `Re-run probe`
     action behind an explicit confirm that says the pad will stop responding until
     replugged, and which *does* need a new backend command (`motion_probe {secs}`)
     that enters raw mode, samples, and exits.
  2. If that command is not built, the page shows the measurements with a
     `measured 17 Nov 2026 · FlyHub 0.1.0` stamp and no meter at all. A dead meter
     is worse than no meter, and an undated measurement is worse than both.
- Stored settings (`gyro_scale`, `accel_per_g`, `max_dps`, invert array) in a mono
  table, tagged `THIS PC · not applied` — the page must say plainly that these
  values are saved and currently do nothing.
- DSU server port and the note that nothing consumes it yet.

**Remove:** four full-width essay cards. Keep 120 words total plus the evidence
table.

**Rule:** do not present a disabled "Enable gyro" toggle. `unsupported` renders no
control at all — a control that can never work is a lie in a different costume.

### 4.7 Dock — Lighting

This is the page the user is angriest about ("no way to put my own picture"), so it
gets the biggest structural change: **preview is local, sending is explicit**.

**Primary:** `Send to dock` (lime, right of the page header and repeated under the
preview on narrow layouts).

**Above the fold — two columns**

Left (512 px): **PreviewWedge** (§5.2), 162 LEDs in the real wedge shape, on an
`--ink-0` well with a 1 px `--rule-1` border. Under it: transport row
`▶ ⏸ · 03 / 50 · speed 2/5 · loop on`, a frame scrub bar, and the **staging
chip**. Note there is no duration in that row: the dock's period byte has
undocumented units, so the preview advances at a fixed 20 fps and says so — a
"2.1 s loop" would be a number the app cannot know.

- `ON DOCK` (stone) when the preview equals what the dock reported,
- `STAGED — not on dock` (amber) plus `Revert` when it differs.

Right (444 px):

- **Source** segmented: `Effect · Picture · Cat · Clock`. This is the fix for the
  current button row where "Cat" and "Clock" sit next to "Apply" as if they were the
  same kind of thing. They are sources, not verbs.
- **Effect tiles**: 4 × 2 grid, each 105 × 72, a mini-wedge animating that effect
  plus its name; hover previews on the big wedge without sending. Selection is
  `--ink-4` + 1 px lime + a small lime tick. Tiles that need two colours carry a
  tiny `2` badge.
  **Drop the `custom` tile from this grid.** `generate(MODE_CUSTOM)` returns
  `"custom frames must be supplied, not generated"`, so the tile can only ever
  produce an error toast — it is a dead button by construction. `Picture` in the
  Source switcher *is* the custom mode, and it should be named that way in the
  hint: *"Custom = your own frames."* Seven tiles remain, so the grid is 4 + 3
  (the empty cell holds the `Picture…` affordance, which is honest and useful).
- **Brightness** slider (1–100 %, ticks, default marker at 70).
- **Speed**: a segmented control whose **range depends on the effect**, exactly as
  `mode_period_range` defines it — 1–5 for pulse / breath / wave / rainbow /
  diagonal, 1–10 for gradient, and fixed at 1 for solid and close. Render the
  control with its full range and **disable** the steps the mode cannot use, rather
  than hiding it, so the user sees *why* gradient has more speeds. Label it
  `2 / 5`. The dock's period is a byte with undocumented timing; **never print
  milliseconds**. Add `faster ← → slower` and the footnote *"Speed steps are the
  dock's own; preview timing is approximate."*
  (The current page offers 1–10 for every mode; `dock_apply_effect` clamps it
  silently, so the slider lies about what was written.)
- **Colours**: two 28 px swatches with hex in mono; second swatch disabled (with
  reason "wave and diagonal use two") for modes that take one.
- **Fix green sparks**: switch + one line: *"Keeps dim values out of the band where
  the green crystal lights alone."* Plus `Compare` (§5.2 split view). The switch is
  `THIS PC` — it is applied by the app at upload time (`spark_floor` in
  `dock_apply_effect`), not a dock setting, so it must not carry `ON DOCK`.
- **Send summary** above the button, computed from the actual frame vector, never
  guessed: `50 frames · 487 packets · brightness 70`. Generated effects are 50
  frames except `breath`, which is frame-count-variable by design (its fade step
  count depends on the colour) — so read `frames.length` from the preview payload.
  Show packets (§5.1), not an invented duration. If a previous upload exists, add
  `last upload: 19 s` and label it as *that* upload, not as a prediction.

**Advanced (collapsed)**

- Direction (4-way segmented), raw mode byte, frame count, last read-back.
- Upload log: packets, duration, result.

**Remove:** the Apply/Cat/Clock/Light-off button row (all four become sources or
menu items); the "Lighting" essay; the "last error" card (→ Diagnostics link plus
an inline receipt); the redundant `stat` trio.

**Data:** `dock_info`, `dock_lighting`, `dock_apply_effect`, `dock_close_light`,
`dock_show_cat`, `dock_show_clock`; new `dock_preview_effect`, `dock_upload_frames`.

### 4.8 Dock — Behaviour

**Primary:** none — these are four independent switches, and four primaries is none.
The page is a settings table.

**Above the fold** — four rows, each: name (the vendor's name in a `mono` aside),
what it actually does in one line, switch, `ON DOCK` tag.

1. `Power display` — *"Plays the charge animation while the pad sits on the dock."*
   (vendor: "Show animation when charging")
2. `Lighting sync` — *"Dock colour follows the controller's."*
3. `Sleep while charging` — *"Turns both lights off while a pad is docked."*
   (vendor: "Intelligent start") — **conflicts with Power display.**
4. `Close with system` — *"Light off when the PC shuts down."*

**Conflict handling (new, and required):** when 3 and 1 are both on, do not write a
paragraph. Show an amber row-level note on both: `Conflicts with Power display` and
a single `Resolve` link that offers the two coherent combinations as radio cards:
`Charge animation` (1 on, 3 off) or `Silent charging` (3 on, 1 off). Writing is
still explicit.

**Advanced:** firmware, UID, nickname (editable), device path, "what the vendor
call each switch" table.

**Remove:** the paragraph explaining the conflict (it becomes the note + resolver),
the "exactly as the vendor app exposes them" filler.

### 4.9 Triggers

**Primary:** `Hold to test` — and it must visibly do something (§5.3).

**Above the fold — two columns**

Left (512 px): **live monitor**, an `--ink-0` well:

```
        ┌──────────── VADER 5 ────────────┐
 L2 ▮▮▮▮▮▯▯▯▯  74 %            R2 ▮▯▯▯ 8 %
 ┌ GRIP L ████████░░  128 ┐  ┌ GRIP R ████░░░░  92 ┐
 ┌ TRIG L ██████░░░░   96 ┐  ┌ TRIG R ██░░░░░░   34 ┐
        └──── event: detent L · 12 ms ago ───────────┘
```

- Four motor bars, one per motor, updated at 20 Hz with 250 ms decay so a short
  frame is still visible. Peak-hold tick in `--txt-3` for 800 ms.
- Two trigger-depth bars, because the whole feature is "shaped by how far you pull".
- Event line: the last detent / impact, with age. This is what proves the engine is
  composing frames rather than the button being dead.
- Engine strip under the monitor: `● RUNNING · source ok · 8 412 frames out` or the
  blocked banner with `Start engine`. **Do not print a frame rate from thin air:**
  `writer_loop` sends at most one frame per `MIN_GAP` (16 ms), so 62.5/s is the hard
  ceiling and real output is lower. Show the measured value, or `frames out: 8 412`
  (a counter, from `stats.frames`) when no rate has been computed. An invented
  three-digit frame rate is impossible on this hardware — 62.5/s is the ceiling —
  and would be exactly the sin this document exists to remove.

Right (444 px):

- **Response curve** (new, 100 px tall): x = trigger depth 0–255, y = trigger output
  0–255, drawn from the current settings. It redraws while a slider moves, so
  "Wake at a light touch" stops being an abstract number. Mark the detent depth with
  a 1 px lime vertical line and the impact threshold as an amber tick.
- **Shape** (expanded): Strength, Wake at a light touch, Full strength at depth,
  Released trigger (the rattle).
- **Detent** (collapsed if off): depth, strength, duration ms.
- **Impact** (collapsed): jump, duration.
- **Presets**: four cards with a 40 px curve thumbnail and one line of feel:
  `Default — even ramp`, `Shooter — sharp detent at 55 %`, `Racing — full by 35 %`,
  `Quiet — gentle, no rattle`. Their values are the four existing functions in
  `Triggers.svelte` (`presets`, `shooter`, `racing`, `quiet`) — keep them, they are
  good defaults; only the presentation changes. Presets **auto-apply** with a
  receipt and an `Undo`: staging them behind `Apply` would add a second click to the
  one interaction where the user wants to feel the difference immediately.

**Advanced (collapsed)**

- Cross-grip leak, grip floor, engine internals (frames, events, source, last error)
  — with a link to Diagnostics instead of a duplicated status card.
- **Motor test** (the old Rumble lab, folded in): four sliders + `Only` buttons in a
  2 × 2 grid of small meters. This is where "is the motor dead or is the setting
  dead" is answered, and it belongs next to the monitor, not on its own nav item.

**Remove:** the "What this is, honestly" card (→ 2 lines under H1 and one footnote:
*"Rumble motors, not force triggers: nothing pushes back."*), the "Engine" essay
card, and the separate Rumble lab nav entry.

**Bug to fix while redesigning:** `class="btn disabled={busy}"` on `Test: light`
(Triggers.svelte:253) — a class named after a binding expression, so the button never
disables and a second click queues an overlapping test. Same note as §5.3.

### 4.10 Diagnostics

Not a settings page — an evidence page.

- **Subsystem table** (same component as the Status matrix, full width, with
  `DETAIL` column): XInput, uinput/SendInput, profile channel, ring light channel,
  trigger engine, dock channel, dock upload. Each row: state, detail, `Fix`.
- **Engine**: `Install`, `Start`, `Stop`, source, driver version (ViGEm/HidHide on
  Windows; root service + udev rule on Linux), last error, restart count.
- **Devices**: enumerated HID devices with product, VID:PID, serial, path, firmware.
- **Log**: 20-line tail in a `well`, mono 11.5 px, `Copy report` — **the report must
  be redacted by construction, not by claim.** It contains device paths and driver
  versions; it must not contain the user's home path expanded into anything beyond
  the log lines themselves, and there are no keys or tokens in this app to leak.
  Say that in the button's tooltip rather than asserting "no secrets" to the user.
- **Setup**: `Re-run first-run setup`, `Backup now`, `Restore`.

### 4.11 Settings and About

One page, two columns. Every row is tagged `THIS PC` (§3.5) — language is the one
exception, tagged `THIS PC` too, but it is mirrored in the strip, so the strip is a
remote control for this page and not a second source of truth.

- Language `Русский / English` (moves here from the rail footer, mirrored in the strip).
- Window: close to tray, start minimised, remember page.
- Startup: start with the system, start the engine with the app.
- Storage: backup folder (picker via `tauri-plugin-dialog`), `Export all settings`.
- Updates: current version, check now (manual; no auto-update promise).
- **About**: one paragraph, protocol credits (openflydigi / OpenVader), licence MIT,
  "not affiliated with Flydigi", the device list from `devices`.

Delete the current About page's four cards; keep the disclaimer as a footer line.

---

## 5. New features

Each is described as UI plus the data contract it needs. None require changing the
existing protocol work.

### 5.1 Picture on the dock (PNG / JPG / GIF)

**Where:** Dock → Lighting → Source: `Picture`. It is a peer of the effects, not a
side button.

**Layout.** Choosing `Picture` re-flows the Lighting page from 2 zones to 3, because
the crop stage alone needs 334 px and cannot live in the 444 px right column:

```
968 px = 248 (wedge, sticky) + 12 + 366 (334 stage + 32 padding) + 12 + 330 (controls)
```

At a main pane under 860 px it becomes one column: crop stage 100 % width, then
controls, then the wedge. The wedge stays visible in every layout — it is the whole
point of the page.

```
┌ SOURCE ─ PICTURE ────────────────────────────────────────────────────────────┐
│ ┌──────────┐  ┌───────────────────────────┐  Fit      (Cover)(Contain)        │
│ │          │  │                           │  Sample   (Point)(Average)       │
│ │  wedge   │  │   crop stage 334 × 304    │  Scale    ────●──── 100 %         │
│ │ preview  │  │   · · · · · · · · · ·     │  ☑ Show LED grid                 │
│ │ 248 wide │  │   (dimmed outside frame)  │  ☑ Loop                          │
│ │          │  │                           │  Frames   20 fps → 120           │
│ └──────────┘  └───────────────────────────┘  Brightness ────●── 70 %          │
│               [ Browse… ]  or drop a file here                               │
│               120 / 200 frames · 1 167 packets · loop 6.0 s (preview)        │
│               [ Preview on wedge ]                        [ Send to dock ]   │
└──────────────────────────────────────────────────────────────────────────────┘
```

**Rules**

- **The crop stage is 334 × 304**, the dock's real sampling canvas (already in
  `proto/pad.rs` as `CROP_WIDTH`/`CROP_HEIGHT`). Draw the stage at that aspect ratio,
  never free-form. Pan by drag, zoom by wheel or slider, clamp to the image bounds.
- **The LED dots drawn on the stage come from `LED_PIXELS`**, not from a redrawn
  grid: the grid is irregular (20 px step every fifth column, asymmetric rows) and a
  "regular" overlay would lie about what the dock samples. 162 dots, 2 px, in
  `--txt-1` at 55 % over the image, in `--ink-0` outside the frame.
- **Two sampling modes.** `Point` = one pixel per LED (matches the firmware's own
  sampler, sharpest). `Average` = a small box around each LED centre (smoother for
  photos, default for photographs, must be labelled as an approximation).
- **GIF:** decode frames, resample to the chosen fps (12 / 15 / 20 / 24), cap at
  **200 frames** (`SAFE_FRAMES`; the hard protocol max is 255 and the byte-count
  field is one byte). Over the cap, do not silently truncate: show the arithmetic
  and the packet cost of each option, then offer `Reduce to 15 fps (150 frames,
  1 459 packets)` or `Trim to 6 s (120 frames, 1 167 packets)`.
- **Size estimate** before sending, in **packets, not seconds** — the dock's write
  is one acknowledged 50-byte packet at a time, so the packet count is exact and the
  duration is not:

  ```
  bytes   = 6 (header) + colours × 3 + frames × 162 × 3
  packets = ceil(bytes / 50)
  ```

  A 50-frame effect is **487 packets**; a 120-frame GIF is **1 167**; a 200-frame
  GIF is **1 945**. `write_led_config` sends them one at a time, and each one waits
  for the dock's acknowledgement (`send` returns as soon as the matching reply
  arrives; 1 s is only the deadline). **The per-packet latency is unmeasured**, so
  the UI shows the packet count and the duration of the *last real upload*, and
  never a prediction. The current copy in `Dock.svelte` — "a few hundred packets, a
  couple of seconds" — is a guess presented as a fact; the honest version is
  `487 packets`.
- **Preview is mandatory** and exact: the preview shows the **sampled 162 dots**,
  i.e. exactly what the dock will play, not the source image. "Preview on wedge"
  renders locally; nothing is sent until `Send to dock`.
- **Alpha:** composited onto black (`#000` = LED off). Say so once: *"Transparent
  areas become unlit LEDs."*
- **Gamma:** the dock is gamma 1.4 and gets `encode_frames` server-side; the preview
  must apply the same encode, or the picture will look darker on the dock than on
  screen. Reuse the backend's generator via `dock_preview_effect` so the preview and
  the dock cannot drift.
- **Spark floor** applies to pictures too; with the switch on, every non-zero channel
  is ≥ 32, which visibly posterises dark photos. Show the split compare (§5.2) before
  sending.
- Persistence: the source image path and crop transform are stored in the app's
  store (`THIS PC`), the frames are not. Reloading the picture re-renders from the
  file; if the file moved, show `file missing — pick it again`.

**Accepts:** `.png .jpg .jpeg .gif .webp` (static webp decodes to one frame).
**Rejects with a reason:** `.svg` ("can't rasterise reliably"), files > 40 MB, and
anything that decodes to zero frames.

**Data contract:** `dock_preview_effect(args) -> { frames: Vec<Vec<[u8;3]>> }` (or
packed `Vec<u8>`), and `dock_upload_frames { args, frames }` which skips the
generator and calls the existing `write_led_config`. Frame decoding can happen in
JS for PNG/JPG; GIF decoding is safer in Rust (`gif` crate) so WebKitGTK and WebView2
behave identically.

### 5.2 Live dock preview (PreviewWedge)

**Purpose:** every slider gets feedback; the user sees the dock before writing to it;
the preview is the same pixels the dock will play.

**Shape:** an SVG with `viewBox="0 0 334 304"` and 162 circles at the coordinates from
`LED_PIXELS` — the same table the firmware sampler uses, not a generated grid.
Measured from it: horizontal pitch inside a row is 18–20 px, vertical pitch between
rows is 14–16 px, and rows are staggered, so **LED radius 5 px** gives a clean dot
with no overlap (nearest neighbours are ~16 px apart on the diagonal). No glow
filters, no antialias fudging. Behind the LEDs, a faint milled outline of the dock
wedge (`--rule-2`, 1 px, no fill) so the shape reads as hardware.

**Render:** 162 fills at 20 fps is within budget in either approach, but pick
**Canvas 2D**, not SVG: mutating 162 `fill` attributes per frame is 3 240 attribute
writes a second and forces style recalculation, while canvas is 162 `arc() + fill()`
calls into a single bitmap. Draw in two passes — all LEDs, then one `globalAlpha
0.22` pass of slightly larger dots for bloom — instead of a blur filter per LED. On
`devicePixelRatio > 1`, size the backing store accordingly or the dots will look
visibly soft next to the crisp chrome.

**States**

| State | Look |
|---|---|
| live/preview | normal, bloom on |
| off (all black) | wedge outline only, label `Ring off` |
| staged ≠ dock | amber `STAGED` chip + `Revert` |
| uploading | 2 px lime progress bar under the wedge (indeterminate until per-packet events exist, §3.6) |
| dock absent | preview still works (it is local); `Send` is blocked with reason |
| reduced motion | one static frame + `Play` |

**Controls:** play/pause, frame scrub (`03 / 50`), loop toggle, and a keyboard map
(`Space` play/pause, `←/→` frame, `Home/End` first/last, `L` loop).

**Compare mode:** pressing `Compare` splits the wedge with a 1 px diagonal rule:
left half rendered with the spark floor off, right half with it on, both animating
from the same frame index. This is the only way "fix green sparks" becomes
self-explanatory. Label the halves `RAW` / `FIXED` in mono 10 px, and add a
`floor 32` note.

**Performance budget:** one 334 × 304 canvas, two draw passes, 20 fps. Skip
painting when the frame index has not advanced, and stop the animation loop entirely
when `document.visibilityState !== "visible"` or the Lighting page unmounts —
otherwise a forgotten preview keeps a core warm while the user plays.

**Data contract:** the preview must be driven by the *backend's* generator, not a
JS re-implementation, or the preview will disagree with the dock on exactly the
quirks the README brags about (the HSL bug, the fade that ignores period). One
command returning all frames (`dock_preview_effect`), cached until a parameter
changes.

### 5.3 Trigger test that visibly does something

**The complaint** is that "Test: full" appears to do nothing. There are four
separate causes, and the redesign must address all of them, not just the styling:

1. **`class="btn disabled={busy}"`** on `Test: light` (Triggers.svelte:253) sets a
   class literally named `disabled={busy}`. It never disables, never looks disabled,
   and clicking while busy queues a second overlapping test with no feedback.
2. **A 600 ms frame with no visual feedback.** `triggers_rumble_test` holds one
   frame for 600 ms, then writes zeros. At the default `gain` and `touch`, that is a
   faint buzz on motors that sit inside the triggers — easily indistinguishable from
   nothing, especially at desktop volume.
3. **The engine can overwrite the test.** The writer loop re-composes frames every
   4 ms with a 16 ms minimum gap. When a game is rumbling, the test frame is
   replaced before your finger registers it, so "test" fails exactly when the user
   is most likely to press it — mid-game. A test must be applied **through** the
   engine (`Shared`), not by a second writer opening the pad behind its back.
   Today there are two writers: `pad_rumble_test` (commands.rs, 500 ms, direct
   `PadHandle`) and `triggers_rumble_test` (daemon, 600 ms, socket). Two writers, two
   durations, one hidraw node.
4. **A stopped engine reports success-shaped silence.** `triggers_stats.running` can
   be false while the page shows sliders that appear live; the only signal is a
   4.2 s toast in the corner.

**The redesign**

1. **`Hold to test`** — a 48 px-tall primary in the live-monitor panel. Press and
   hold: frames stream at 30 Hz for as long as held (max 5 s, then auto-release).
   Release: a 120 ms tail and a receipt `Fired 4 motors · 1.8 s · 54 frames`.
   This replaces the two one-shot buttons; the value is that the user can hold it
   and listen while watching the bars.
2. **The monitor is the feedback.** While held, the four motor bars fill from the
   actual composed frame — not from the slider values — and the trigger bars show
   the *simulated pull* ramping 0 → 255 over 1.2 s so the shaping is visible. Label
   it `simulated pull` in mono 10 px so nobody thinks a real trigger is moving.
3. **Which motors fire, named.** Under the bars, four chips light in sequence:
   `GRIP L · GRIP R · TRIG L · TRIG R`. A motor that is configured to 0 stays
   hollow with a tooltip: `silent by design (released trigger = 0)`.
4. **Solo test** — the folded-in Rumble lab: four small rows with a 4 px bar and an
   `Only` link. Clicking fires 600 ms on that motor only, and the row shows
   `sent 600 ms` for 2 s. This answers "is the motor dead".
5. **Engine gate** — if `triggers_stats.running` is false or `source_ok` is false,
   `Hold to test` is `blocked` with an inline reason and a `Start engine` fix; the
   monitor shows `—` values with a hollow dot, never zeros that look like silence.
6. **A detent/impact logger** — the event line keeps the last three events with
   age; pressing the physical trigger while the engine sees game rumble leaves a
   mark. This is how the user verifies the detent threshold without a game.

**Data contract:** `triggers_test_frame { hold: bool }` or reuse
`triggers_rumble_test` with a duration; plus a `triggers_last_frame` read at 20 Hz
returning `{ grip_l, grip_r, trig_l, trig_r, pos_l, pos_r, event }`. If a polling
command is too chatty, emit a Tauri event `triggers://frame` at 20 Hz only while the
Triggers page is mounted. The fallback (no backend change) is to show the *sent*
levels with a 250 ms decay and label them `sent` instead of `measured` — honest,
but second best.

**The one backend change this page actually needs** is single-ownership of the
hidraw node: the test must write into the engine's `Shared.test_override` (a level
plus an expiry) so the writer loop emits it, and `pad_rumble_test` must be removed
from the Commands page or routed through the engine too. Until that exists, the
page must say so: with the engine running, label the solo test `sent to engine` and
accept that a live game can mask it. Do not hide it.

### 5.4 First-run wizard

**Trigger:** no `app.onboarded` flag, or `Setup guide` in the rail footer, or
`Re-run setup` in Diagnostics. Four steps, one screen each, progress `1 · 2 · 3 · 4`
in mono at the top, `Skip` on every step, `Esc` asks once and then exits with
defaults (nothing is written to hardware by skipping).

**Step 1 — Language.** Two large cards, `Русский` / `English`, selected = 1 px lime
border + tick. Applies immediately (the wizard itself retranslates). One line:
*"You can change this later in Settings."*

**Step 2 — Wake the pad.** The real blocker: a sleeping pad is not on the USB bus,
so nothing else works. A live detection dot plus:

> Press any button on the controller. Keep it awake during setup — the app cannot
> wake it for you.

`Detected · Vader 5 Pro · firmware 1.0.0.9` appears inline in lime. `Skip for now`
stays available. No auto-retry spam; re-probe every 1.5 s while visible.

**Step 3 — Read and back up.** Read firmware, battery, four profile slots, the
active slot, the ring-light config. Show a compact table and then the important
part:

> **Back up before changing anything.** FlyHub will read your four profiles and
> save a JSON file you can restore later. Nothing is written to the controller in
> this step.

`Back up now` writes `flyhub-backup-2026-12-07.json` to the configured folder via
`tauri-plugin-dialog` (already initialised in `lib.rs`, so no backend work), shows
the full path with `Open folder`, and a `Restore` reminder. The wizard must not
write a profile.

One honesty requirement: **the backup format does not exist yet.** `profiles_read`
returns the raw 840-byte blob plus `keys`; export is the front end serialising
`{version, date, slots: [{slot, title, blob, keys}]}` and import is the reverse
through `profile_write`, with a diff shown before writing. Do not ship a `Back up`
button before import exists — a backup you cannot restore is a worse lie than no
backup.

**Step 4 — Dock check.** `Plug the CD2 in.` Live detection, then read the current
effect and the four switches and show them read-only: *"This is what your dock is
doing now. FlyHub hasn't changed it."* A `Send a test frame` button (a 2 s solid
lime, safe, reversible) lets the user confirm the pipeline before trusting it.

**Finish** → Status page with the capability matrix, where anything still blocked
is already labelled.

**Design rules:** no modal inside a modal, no "next" enabled before a non-skippable
step completes (all are skippable), focus moves to the step heading on change,
`aria-live` announces detection results, and the wizard is fully keyboard-driven.

---

## 6. Component inventory

Svelte 5. `src/lib/ui/`, runes only (`$state`, `$derived`, `$props`, `$bindable`),
snippets for slots. No component may read `app.css` global classes for its own
appearance; globals are tokens and resets only.

| Component | File | Props (key) | States |
|---|---|---|---|
| `App` | `App.svelte` | — | route, toast→log |
| `DeviceStrip` | `ui/DeviceStrip.svelte` | `pad`, `dock`, `engine`, `lang` | connected / asleep / degraded / error |
| `DeviceCell` | `ui/DeviceCell.svelte` | `kind`, `name`, `dot`, `battery`, `line2`, `href` | same + hover |
| `Rail` | `ui/Rail.svelte` | `groups`, `current` | default / active / tagged |
| `RailGroup` | `ui/RailGroup.svelte` | `label`, `items` | — |
| `PageHeader` | `ui/PageHeader.svelte` | `eyebrow`, `title`, `lede`, `snippet action` | — |
| `Card` | `ui/Card.svelte` | `title`, `code`, `tag`, `state`, `snippet actions` | plain / degraded / blocked / unsupported |
| `Section` | `ui/Section.svelte` | `title`, `open`, `count` | collapsed / open |
| `Row` | `ui/Row.svelte` | `label`, `hint`, `tag`, `snippet control` | default / disabled / conflict |
| `KeyValue` | `ui/KeyValue.svelte` | `label`, `value`, `unit`, `mono` | — |
| `Button` | `ui/Button.svelte` | `variant: primary\|secondary\|ghost\|danger`, `size`, `busy`, `progress` | rest / hover / active / focus / busy / disabled |
| `IconButton` | `ui/IconButton.svelte` | `label`, `icon` | rest / hover / focus |
| `Toggle` | `ui/Toggle.svelte` | `checked` (`$bindable`), `label`, `disabled`, `pending` | off / on / pending / disabled |
| `Slider` | `ui/Slider.svelte` | `value` (`$bindable`), `min`, `max`, `step`, `default`, `unit`, `format` | rest / hover / focus / disabled |
| `Segmented` | `ui/Segmented.svelte` | `options`, `value` (`$bindable`), `size` | selected / disabled |
| `Select` | `ui/Select.svelte` | `value`, `options`, `placeholder`, `searchable` | rest / open / invalid |
| `Swatch` | `ui/Swatch.svelte` | `value`, `presets`, `disabled` | rest / open |
| `StatusPill` | `ui/StatusPill.svelte` | `state: ready\|degraded\|blocked\|unknown\|unsupported`, `label`, `compact` | 5 |
| `Dot` | `ui/Dot.svelte` | `state`, `pulse` | 5 + pulsing |
| `Tag` | `ui/Tag.svelte` | `kind: pad\|dock\|pc\|live\|none` | 5 |
| `Gated` | `ui/Gated.svelte` | `gate`, `label`, `snippet` | ready / gated |
| `GateBanner` | `ui/GateBanner.svelte` | `gate`, `onDetails` | blocked / degraded |
| `Receipt` | `ui/Receipt.svelte` | `state: ok\|err\|info`, `text`, `onRetry` | ok / err / info, auto-dismiss 8 s |
| `Meter` | `ui/Meter.svelte` | `value`, `max`, `peak`, `orientation`, `label` | idle / live / peak / silent-by-design |
| `PreviewWedge` | `ui/PreviewWedge.svelte` | `frames`, `frame`, `brightness`, `compare`, `playing` | live / staged / uploading / off / reduced-motion |
| `EffectTile` | `ui/EffectTile.svelte` | `mode`, `selected`, `needsTwoColours`, `onPreview` | rest / hover-preview / selected / unsupported |
| `CropStage` | `ui/CropStage.svelte` | `src`, `zoom`, `offset`, `mode`, `showDots` | empty / loaded / drag / out-of-bounds |
| `FrameBudget` | `ui/FrameBudget.svelte` | `frames`, `cap`, `fps`, `estimateBytes` | ok / over-cap / empty |
| `Timeline` | `ui/Timeline.svelte` | `index`, `count`, `playing`, `markers` | idle / playing / scrubbing |
| `MotorDiagram` | `ui/MotorDiagram.svelte` | `levels`, `positions`, `events` | idle / live / gated |
| `CurveGraph` | `ui/CurveGraph.svelte` | `settings` | live |
| `Matrix` | `ui/Matrix.svelte` | `rows` | sorted by state |
| `EmptyState` | `ui/EmptyState.svelte` | `title`, `line`, `action` | — |
| `Modal` | `ui/Modal.svelte` | `open`, `title`, `size` | open / closing |
| `Wizard` | `ui/Wizard.svelte` | `steps`, `index`, `onDone` | step / done |
| `Keycap` | `ui/Keycap.svelte` | `label`, `recording` | rest / recording |
| `Toast` | `ui/Toast.svelte` | `kind`, `text` | — (background events only) |

Structural notes

- `Button` owns its own focus/press/disabled visuals; pages never style buttons.
- `Slider` renders label on the left, track in the middle, numeric field on the
  right (36 px, mono, `--txt-2`). The numeric field is an input, not a label: typing
  `72` must work. Double-click the label resets to `default`.
- `Toggle` renders `On` / `Off` text next to the track (state is never colour-only).
- `Card` takes `state` and draws the 1 px left edge for degraded/blocked, so state
  lives in one place.
- `PreviewWedge` is the only component allowed to contain a glow.
- Anything showing 162 LEDs must take frames as `Uint8Array` (486 bytes/frame), not
  an array of objects — 50 frames of objects is 8 100 allocations per render.

---

## 7. Accessibility and keyboard

### Contrast (measured, WCAG 2.1 AA)

| Pair | Ratio | Verdict |
|---|---|---|
| `--txt-1` on `--ink-2` | 15.9:1 | AAA |
| `--txt-2` on `--ink-2` | 8.4:1 | AAA |
| `--txt-3` on `--ink-2` | 5.1:1 | AA (labels ≥ 11 px) |
| `--txt-4` on `--ink-2` | 3.4:1 | borders and ticks only — never text |
| `--lime` on `--ink-2` | 13.7:1 | AAA |
| `--amber` on `--ink-2` | 9.5:1 | AAA |
| `--clay` on `--ink-2` | 6.0:1 | AA |
| `--on-lime` on `--lime` | 14.3:1 | AAA |

Rules: body text ≥ 4.5:1, large text ≥ 3:1, non-text UI boundaries ≥ 3:1. **Input
borders use `--txt-4` (3.4:1 vs ink-2, 3.1:1 vs the ink-3 field fill) as the resting
state** — the border must clear 3:1 against *both* surfaces it touches. On focus the
border switches to `--lime` 1 px + the 2 px outline; on invalid, `--clay`.

Because `--txt-4` sits at 3.4:1 it is a **non-text token**: borders, ticks, the LED
grid overlay. Any label, version string, path or slot code uses `--txt-3` (5.1:1) or
brighter. This is the one rule most likely to be broken by accident, so the token
name should be `--edge` rather than `--txt-4` — rename it in the CSS, keep the
hex.

### Focus

- `:focus-visible` only; mouse clicks never leave a ring.
- Ring: `outline: 2px solid var(--lime); outline-offset: 2px; border-radius: 2px`.
  On lime-filled buttons, invert: `outline-color: var(--on-lime)`.
- Never `outline: none` without a replacement. Never a 1 px ring at 0.5 opacity.
- Focus never moves on its own except: opening a modal/sheet (to the heading), and
  closing it (back to the trigger element).

### Keyboard map

| Key | Action |
|---|---|
| `Tab` / `Shift+Tab` | through strip → rail → content |
| `↑` `↓` `Home` `End` in rail | roving focus between items (one tab stop for the rail) |
| `Enter` / `Space` | activate, toggle, press-hold test |
| `←` `→` on a slider | ±1 step; `Shift` ±10; `PageUp/PageDown` ±10 % |
| `Home` / `End` on a slider | min / max |
| `Esc` | close sheet/modal/wizard step; cancel a key learn |
| `Space` on the wedge | play / pause |
| `←` `→` on the wedge | previous / next frame |
| `Ctrl+1…9` | jump to the first nine rail items |
| `Ctrl+K` (P2) | command palette: pages and the five main actions |
| `?` (P2) | shortcut sheet |

`Hold to test` must also work with the keyboard: `Space` keydown starts, `keyup`
stops, so a keyboard user gets the same feel as a mouse user.

### Screen readers

- Strip status changes: `role="status"`, `aria-live="polite"`, debounced 500 ms, one
  sentence per change: "Dock connected, charging".
- Errors: `role="alert"`, announced once, then remain in the receipt/log.
- `PreviewWedge`: the canvas carries `role="img"` plus `aria-label` summarising,
  never enumerating — "Dock preview, Pulse, 50 frames, looping, frame 12". Because a
  canvas is opaque to assistive tech, the same sentence is also a **visible** line
  under the wedge (nobody memorises LED positions), and `aria-live="off"` so the
  frame counter does not chatter.
- `Meter`: `role="meter"` with `aria-valuemin/max/now` and `aria-valuetext` including
  units ("left grip 128 of 255").
- `Slider`: `aria-valuetext` in human units ("70 percent", "speed 2 of 5").
  Never announce the raw 0.3–1.6 gain as "0.35" without a unit.
- `Toggle`: `role="switch"`, `aria-checked`, accessible name from the row label, and
  the words On/Off in the DOM.
- Disabled-but-focusable controls: `aria-disabled="true"` plus `aria-describedby`
  pointing at the reason. This is why `Gated` keeps them focusable.
- Decorative SVG: `aria-hidden="true"`, `focusable="false"`.

### Other accessibility rules

- **Never colour alone.** Every state has a glyph and a word (§3.3).
- **Hit targets:** 28 × 28 minimum for any pointer target, 32 × 32 for row controls,
  40 px height for primary buttons, 44 px row height. Desktop density is not licence
  to ship 14 px switches.
- **Text scaling:** the layout must survive 125 % type without clipping; no fixed
  heights on anything containing text.
- **Reduced motion:** honoured for transitions and for the wedge (static frame).
- **Reduced transparency:** no transparency to reduce; scrims and wells are solid.
- **Language:** the strip toggle and Settings both write the same `i18n.lang`; the
  document `lang` attribute must update so screen readers switch voice.
- **No timeouts** except the 10 s key-learn and the 5 s max hold; both announce a
  countdown in the last 3 s and can be cancelled.
- **Error text is not a stack trace.** Raw errors are reachable via `Details` only.

---

## 8. What to delete

A checklist, because most of this project's "cheap" feel is additive.

- [ ] `body` radial gradients; `backdrop-filter` on the sidebar.
- [ ] Gradient primary button; gradient range track; white slider thumb with glow.
- [ ] `--radius: 14px` and the `.card` gradient.
- [ ] Emoji nav icons and the whole `.nav-icon` concept.
- [ ] The three-`stat` grid rhythm on every page (`.grid-3` with `.stat` × 3).
- [ ] Page-header connection pills (`.pill.ok/.err` next to `h1`).
- [ ] `.pre` error dumps on working pages.
- [ ] The "last error" card that duplicates a toast.
- [ ] The 4-button row `Apply / Cat / Clock / Light off`.
- [ ] The Rumble lab nav item (folded into Triggers).
- [ ] The About nav item (folded into Settings).
- [ ] Every prose block longer than ~40 words. Counted in the current views:
      **Motion 4 (up to 126 words), Buttons 3 (121, 112), About 3, Profiles 2,
      Triggers 2, Rumble lab 1** — 15 blocks. `Motion` and `Buttons` alone carry
      ~600 words of essay; that is where the "looks like a README" feeling comes
      from.
- [ ] `font-size: 14px` body default and the 11 px labels below the AA line.
- [ ] `notify()` as the primary write feedback (keep for background events only).

---

## 9. Implementation order

**P0 — the complaints.** Ship these first; they change how the app feels before any
feature work.

1. Tokens, reset, type scale, delete the gradients (§1, §8). ~1 day.
2. `DeviceStrip` + grouped rail + `PageHeader` (§2). ~1.5 days.
3. `Gate` resolvers + `Gated` + `GateBanner` + `Receipt` (§3). ~2 days. Fix the
   `class="btn disabled={busy}"` bug on day one.
4. Status page with the capability matrix (§4.1). ~1.5 days.
5. Triggers live monitor + `Hold to test` + response curve (§4.9, §5.3). ~2 days.

**P1 — the missing features.**

6. `PreviewWedge` + explicit staging + effect tiles (§5.2, §4.7). ~2.5 days.
7. Picture upload + crop stage + frame budget (§5.1). ~2.5 days.
8. Dock behaviour conflict resolver; Profiles dirty state; Buttons table-first
   rewrite. ~2 days.
9. First-run wizard + backup (§5.4). ~1.5 days.

**P2 — polish.**

10. Diagnostics page, activity log, command palette, `?` sheet, RU copy pass.
11. Device line-art SVGs; empty states; reduced-motion audit.

---

## 10. Backend requests implied by this design

Front-end only, but the UI cannot be honest without these. None changes the protocol.

| Need | Why | Command / event |
|---|---|---|
| Generate effect frames without sending | preview must match the dock exactly | `dock_preview_effect(args) -> frames` |
| Upload pre-made frames | pictures and GIFs bypass the generator | `dock_upload_frames(args, frames)` |
| Deterministic sample of one image | one implementation of `LED_PIXELS` sampling | `dock_sample_image(path, crop, mode) -> frames` |
| Last composed trigger frame | the live meter and the "which motors fire" chips | `triggers://frame` event at 20 Hz while mounted |
| Hold-style test | press-and-hold instead of a 500 ms one-shot | `triggers_hold { levels, ms }` or start/stop |
| **Single writer for the pad** | the test and the engine both open hidraw today; the engine overwrites a test frame within 16 ms | `Shared.test_override`, and `pad_rumble_test` routed through the engine |
| Key-learn | capture a raw pad button for the binding editor | `pad://button` event |
| Profile export/import | backup, restore, diff | `profile_export`, `profile_import` |
| Window size | 1240 × 880 / min 1024 × 720 | `tauri.conf.json` |
| Per-packet upload progress | honest progress on the dock | extend `dock-upload-*` events |

Timing honesty: the dock's frame interval is a byte with undocumented units. Show
`speed 1–5`, never milliseconds, unless someone measures it and writes the number
into `docs/`.

---

## 11. Design decisions worth arguing about

1. **Lime, not blue.** Blue is the default of every companion app; lime is the
   hardware. If it reads too aggressive, the fallback is `#E4E1D6` paper as the
   accent and lime only for live dots — but then the app loses its one loud note.
2. **Nav is text-only.** Icons would be prettier if drawn by hand; emoji are not an
   option and a custom set is a week of work for a utility. Text plus a lime bar is
   calmer and matches the instrument idea.
3. **No "Overview" dashboard of charts.** The Status page is a truth table, not
   analytics. There is no time-series data worth charting, and fake charts are the
   fastest way back to looking cheap.
4. **Explicit send on the dock.** Local preview plus `Send to dock` costs one extra
   click and buys the user the ability to try seven effects without seven uploads.
5. **The wizard writes nothing to flash.** Reading and backing up is safe; writing
   during onboarding is how trust is lost.
6. **`Status` is the home page, not `Controller`.** The controller page is the
   most-used once you are set up, but the first question a new user has is "what
   works?", and that question is about both devices at once. The cost is one extra
   click to the pad on every launch; the gain is that the app answers its hardest
   question before the user has to ask it.
7. **The dock is where the next week of work goes.** Three of the user's four
   complaints touch it (cheap look, no picture, dead-looking buttons) and it is the
   only page with a genuinely new artefact — the 162-LED preview. The controller
   pages are mostly consolidation.

### 11.1 Open questions for the user

Not blocking; decide before P1 lands.

- **Picture on the dock: what happens on a static image?** One frame, or a slow
  breathing cycle so it feels alive on the shelf? (Recommendation: one frame, with
  the `Breath` effect available separately — a photo that pulses looks like a
  broken panel.)
- **Clock as a source or an effect?** The clock is generated by the host from
  `Date` and uploaded as frames, so it goes stale the moment the app closes. That
  is a real limitation to state in the UI: *"Shows the time at upload; the dock has
  no clock of its own."* Confirm the wording rather than implying a live clock.
- **Multiple pads.** The rail and strip assume one pad. If a second Vader ever
  appears, the strip's pad cell becomes a selector — worth designing now only if it
  is likely.
