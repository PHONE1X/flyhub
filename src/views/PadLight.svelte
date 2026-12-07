<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  let { notify } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
  }>();

  type PadLighting = {
    brightness: number;
    led_count: number;
    mode: number;
    grip_sync: boolean;
    click_feedback: boolean;
    cycle_time: number;
    loop_start: number;
    loop_end: number;
    frames: [number, number, number][][];
  };

  let lighting = $state<PadLighting | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let colour = $state("#3aaef0");
  let brightness = $state(50);

  function hexToRgb(hex: string): [number, number, number] {
    const v = hex.replace("#", "");
    return [
      parseInt(v.slice(0, 2), 16),
      parseInt(v.slice(2, 4), 16),
      parseInt(v.slice(4, 6), 16),
    ];
  }

  async function read() {
    try {
      lighting = await invoke<PadLighting>("padled_get");
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  async function write(label: string, fn: () => Promise<unknown>) {
    busy = true;
    try {
      await fn();
      notify(label, "ok");
      await read();
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  let ledCount = $derived(lighting?.led_count ?? 12);
  let isOff = $derived(
    lighting
      ? lighting.brightness === 0 &&
        lighting.mode === 0 &&
        lighting.frames.every((f) => f.every((c) => c[0] === 0 && c[1] === 0 && c[2] === 0))
      : false,
  );
</script>

<div class="page-head">
  <div>
    <h1>Pad light</h1>
    <div class="sub">The ring on the controller, including the low-charge blink</div>
  </div>
  {#if lighting}
    <span class="pill" class:ok={isOff} class:err={!isOff}>
      {isOff ? "completely off" : "lit"}
    </span>
  {/if}
</div>

<div class="card">
  <div class="card-title">Turn it off completely</div>
  <div class="card-hint">
    One black frame at zero brightness. The pad plays stored frames rather than
    generating light, so this is the frame that has nothing to show — and with
    the LED controller given nothing, the red blink at low charge has nothing to
    blink on either. That is the practical answer: nothing in the SDK, the vendor
    app or the register space the community has mapped exposes a "no blink"
    switch, so the ring is silenced instead.
  </div>

  <div class="btn-row">
    <button
      class="btn primary"
      disabled={busy}
      onclick={() => write("Pad light off", () => invoke("padled_off"))}
    >
      Turn the light off
    </button>
    <button class="btn" disabled={busy} onclick={read}>Read current</button>
  </div>
</div>

<div class="card">
  <div class="card-title">What the ring is doing now</div>
  {#if error}
    <div class="pre">{error}</div>
  {:else if lighting}
    <div class="grid-3">
      <div class="stat">
        <span class="stat-label">Brightness</span>
        <span class="stat-value">{lighting.brightness}</span>
      </div>
      <div class="stat">
        <span class="stat-label">Mode</span>
        <span class="stat-value">{lighting.mode}</span>
      </div>
      <div class="stat">
        <span class="stat-label">LEDs</span>
        <span class="stat-value">{lighting.led_count}</span>
      </div>
    </div>
    <div class="card-hint" style="margin-top:10px">
      {lighting.frames.length} stored frame{lighting.frames.length === 1 ? "" : "s"},
      loop {lighting.loop_start}–{lighting.loop_end}, {lighting.cycle_time} units per
      frame{lighting.grip_sync ? ", reacts to rumble" : ""}.
    </div>
  {:else}
    <div class="card-hint">Press "Read current" — the pad answers command 167.</div>
  {/if}
</div>

<div class="card">
  <div class="card-title">Colour and brightness</div>

  <div class="row">
    <div class="row-label">Colour</div>
    <input class="color-input" type="color" bind:value={colour} />
  </div>

  <div class="slider-row">
    <span class="slider-label">Brightness</span>
    <input type="range" min="1" max="100" bind:value={brightness} />
    <span class="slider-value">{brightness}%</span>
  </div>

  <div class="btn-row">
    <button
      class="btn"
      disabled={busy}
      onclick={() =>
        write("Solid colour", () =>
          invoke("padled_solid", { colour: hexToRgb(colour), brightness, leds: ledCount }))}
    >
      Solid
    </button>
    <button
      class="btn"
      disabled={busy}
      onclick={() =>
        write("Rainbow", () => invoke("padled_rainbow", { brightness, leds: ledCount, frames: 10 }))}
    >
      Rainbow
    </button>
  </div>
</div>

<div class="card">
  <div class="card-title">A note on the blink</div>
  <div class="card-hint">
    If you want the ring lit but the blink gone, that is a different thing and I
    have not found a way to do it: the blink is drawn by the pad's own LED
    controller on a low battery, and no command in the vendor SDK, the vendor app
    or the A0 register space turns it off. Two honest options: light off
    completely, which silences it, or keep the light on and accept the blink. If
    you find a firmware setting that disables it, tell me and I will add it.
  </div>
</div>
