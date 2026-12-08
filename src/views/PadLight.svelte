<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { i18n } from "../lib/i18n.svelte";

  let { notify } = $props<{ notify: (t: string, k?: "ok" | "err" | "") => void }>();
  const t = i18n.t;

  type Lighting = {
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

  let lighting = $state<Lighting | null>(null);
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
      lighting = await invoke<Lighting>("padled_get");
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

  let ledCount = $derived(lighting?.led_count ?? 10);
  let isOff = $derived(lighting ? lighting.brightness === 0 || lighting.mode === 0 : false);

  onMount(read);
</script>

<div class="page-head">
  <div>
    <h1>{t("light.title")}</h1>
    <div class="sub">{t("light.sub")}</div>
  </div>
  {#if lighting}
    <span class="pill" class:ok={isOff} class:err={!isOff}>
      {isOff ? t("light.off") : t("light.lit")}
    </span>
  {/if}
</div>

<div class="card">
  <div class="card-title">{t("light.turnOff")}</div>
  <div class="card-hint">{t("light.turnOffHint")}</div>
  <div class="btn-row">
    <button class="btn primary" disabled={busy} onclick={() => write(t("light.offDone"), () => invoke("padled_off"))}>
      {t("light.turnOff")}
    </button>
    <button class="btn" disabled={busy} onclick={read}>{t("light.readCurrent")}</button>
  </div>
</div>

<div class="card">
  <div class="card-title">{t("light.now")}</div>
  {#if error}
    <div class="pre">{error}</div>
  {:else if lighting}
    <div class="grid-3">
      <div class="stat">
        <span class="stat-label">{t("light.brightness")}</span>
        <span class="stat-value">{lighting.brightness}</span>
      </div>
      <div class="stat">
        <span class="stat-label">{t("light.mode")}</span>
        <span class="stat-value">{lighting.mode}</span>
      </div>
      <div class="stat">
        <span class="stat-label">{t("light.leds")}</span>
        <span class="stat-value">{lighting.led_count}</span>
      </div>
    </div>
    <div class="card-hint" style="margin-top:10px">
      {t("light.framesNote", lighting.frames.length, lighting.loop_start, lighting.loop_end)}
    </div>
  {:else}
    <div class="card-hint">{t("light.readHint")}</div>
  {/if}
</div>

<div class="card">
  <div class="card-title">{t("light.colour")}</div>
  <div class="row">
    <div class="row-label">{t("light.colourLabel")}</div>
    <input class="color-input" type="color" bind:value={colour} />
  </div>
  <div class="slider-row">
    <span class="slider-label">{t("light.brightness")}</span>
    <input type="range" min="1" max="100" bind:value={brightness} />
    <span class="slider-value">{brightness}%</span>
  </div>
  <div class="btn-row">
    <button
      class="btn"
      disabled={busy}
      onclick={() =>
        write(t("light.solidDone"), () =>
          invoke("padled_solid", { colour: hexToRgb(colour), brightness, leds: ledCount }))}
    >
      {t("light.solid")}
    </button>
    <button
      class="btn"
      disabled={busy}
      onclick={() => write(t("light.rainbowDone"), () => invoke("padled_rainbow", { brightness, leds: ledCount, frames: 10 }))}
    >
      {t("light.rainbow")}
    </button>
  </div>
</div>

<div class="card">
  <div class="card-title">{t("light.blinkNote")}</div>
  <div class="card-hint">{t("light.blinkHint")}</div>
</div>
