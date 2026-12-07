<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let { notify, dockOnline } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
    dockOnline: boolean;
  }>();

  type DockInfo = {
    device_type: number;
    product: string;
    firmware: string | null;
    uid: string;
    nickname: string | null;
    sleep_when_charging: boolean;
    led_sync: boolean;
    close_with_system: boolean;
    show_animation_when_charging: boolean;
  };

  type LedConfig = {
    mode: number;
    mode_name: string;
    brightness: number;
    period: number;
    direction: number;
    colours: [number, number, number][];
    frame_count: number;
  };

  type LightingState = {
    config: LedConfig;
    status: { charging: boolean; level: number } | null;
  };

  const modes = [
    { id: "pulse", label: "Pulse" },
    { id: "breath", label: "Breath" },
    { id: "gradient", label: "Gradient" },
    { id: "wave-gradient", label: "Wave" },
    { id: "rainbow", label: "Rainbow" },
    { id: "diagonal-flow", label: "Diagonal" },
    { id: "solid", label: "Solid" },
    { id: "custom", label: "Custom" },
  ];

  let info = $state<DockInfo | null>(null);
  let lighting = $state<LightingState | null>(null);
  let error = $state<string | null>(null);

  let mode = $state("pulse");
  let brightness = $state(70);
  let period = $state(2);
  let direction = $state(1);
  let colour1 = $state("#3aaef0");
  let colour2 = $state("#7c5cff");
  let sparkFix = $state(true);
  let busy = $state(false);

  function hexToRgb(hex: string): [number, number, number] {
    const v = hex.replace("#", "");
    return [
      parseInt(v.slice(0, 2), 16),
      parseInt(v.slice(2, 4), 16),
      parseInt(v.slice(4, 6), 16),
    ];
  }

  async function refresh() {
    try {
      info = await invoke<DockInfo>("dock_info");
      lighting = await invoke<LightingState>("dock_lighting");
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  async function setSwitch(name: string, value: boolean) {
    try {
      await invoke("dock_set_switch", { name, value });
      notify(`${name.replaceAll("_", " ")}: ${value ? "on" : "off"}`, "ok");
      await refresh();
    } catch (e) {
      notify(String(e), "err");
    }
  }

  async function apply() {
    busy = true;
    try {
      const colours: [number, number, number][] = [hexToRgb(colour1)];
      if (["wave-gradient", "diagonal-flow"].includes(mode)) {
        colours.push(hexToRgb(colour2));
      }
      await invoke("dock_apply_effect", {
        args: {
          mode,
          brightness,
          period,
          direction,
          colours,
          // 32 is the floor that removes the green sparks: the dock's LEDs are
          // not equally bright below it and green lights alone.
          spark_floor: sparkFix ? 32 : 0,
        },
      });
      await refresh();
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  async function lightOff() {
    try {
      await invoke("dock_close_light");
      notify("Dock lighting off", "ok");
      await refresh();
    } catch (e) {
      notify(String(e), "err");
    }
  }

  async function showCat() {
    busy = true;
    try {
      await invoke("dock_show_cat", { brightness, period: 3 });
      notify("Cat animation uploaded", "ok");
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  async function showClock() {
    const now = new Date();
    try {
      await invoke("dock_show_clock", {
        hours: now.getHours(),
        minutes: now.getMinutes(),
        brightness,
      });
      notify("Clock uploaded", "ok");
    } catch (e) {
      notify(String(e), "err");
    }
  }

  onMount(refresh);
</script>

<div class="page-head">
  <div>
    <h1>Charging dock</h1>
    <div class="sub">Flydigi CD2 — 162 LEDs, four switches, charge state</div>
  </div>
  <span class="pill" class:ok={dockOnline} class:err={!dockOnline}>
    {dockOnline ? "connected" : "not found"}
  </span>
</div>

{#if info}
  <div class="grid-3">
    <div class="stat">
      <span class="stat-label">Firmware</span>
      <span class="stat-value">{info.firmware ?? "—"}</span>
    </div>
    <div class="stat">
      <span class="stat-label">Pad on dock</span>
      <span class="stat-value">
        {lighting?.status
          ? lighting.status.level >= 6
            ? "full"
            : lighting.status.charging
              ? `${lighting.status.level}/5`
              : "idle"
          : "—"}
      </span>
    </div>
    <div class="stat">
      <span class="stat-label">Lighting now</span>
      <span class="stat-value">{lighting?.config.mode_name ?? "—"}</span>
    </div>
  </div>
{/if}

<div class="card" style="margin-top:14px">
  <div class="card-title">Switches</div>
  <div class="card-hint">
    The four on-device settings, exactly as the vendor app exposes them.
  </div>

  {#if info}
    <div class="row">
      <div>
        <div class="row-label">Power display</div>
        <div class="row-hint">
          Play the charge animation while the controller sits on the dock.
        </div>
      </div>
      <button
        class="switch"
        class:on={info.show_animation_when_charging}
        aria-label="Power display"
        onclick={() =>
          setSwitch("power_display", !info!.show_animation_when_charging)}
      ></button>
    </div>

    <div class="row">
      <div>
        <div class="row-label">Lighting sync</div>
        <div class="row-hint">
          Keep the dock's colour in step with the controller's.
        </div>
      </div>
      <button
        class="switch"
        class:on={info.led_sync}
        aria-label="Lighting sync"
        onclick={() => setSwitch("led_sync", !info!.led_sync)}
      ></button>
    </div>

    <div class="row">
      <div>
        <div class="row-label">Sleep while charging</div>
        <div class="row-hint">
          The vendor calls this "Intelligent start". What it really does is turn
          the lighting off on both devices for as long as a controller is docked —
          which is why it conflicts with the charge animation.
        </div>
      </div>
      <button
        class="switch"
        class:on={info.sleep_when_charging}
        aria-label="Sleep while charging"
        onclick={() =>
          setSwitch("sleep_when_charging", !info!.sleep_when_charging)}
      ></button>
    </div>

    <div class="row">
      <div>
        <div class="row-label">Close with the system</div>
        <div class="row-hint">Turn the dock's light off when the computer shuts down.</div>
      </div>
      <button
        class="switch"
        class:on={info.close_with_system}
        aria-label="Close with the system"
        onclick={() => setSwitch("close_with_system", !info!.close_with_system)}
      ></button>
    </div>
  {/if}
</div>

<div class="card">
  <div class="card-title">Lighting</div>
  <div class="card-hint">
    The dock plays frames rather than generating them, so every effect is built
    here and uploaded — a few hundred packets, a couple of seconds.
  </div>

  <div class="mode-grid">
    {#each modes as m}
      <button
        class="mode"
        class:active={mode === m.id}
        onclick={() => (mode = m.id)}
      >
        {m.label}
      </button>
    {/each}
  </div>

  <div style="margin-top:16px">
    <div class="slider-row">
      <span class="slider-label">Brightness</span>
      <input type="range" min="1" max="100" bind:value={brightness} />
      <span class="slider-value">{brightness}%</span>
    </div>
    <div class="slider-row">
      <span class="slider-label">Frame interval</span>
      <input type="range" min="1" max="10" bind:value={period} />
      <span class="slider-value">{period}</span>
    </div>

    <div class="row">
      <div>
        <div class="row-label">Colours</div>
        <div class="row-hint">
          A second colour is used by the wave and diagonal effects.
        </div>
      </div>
      <div style="display:flex;gap:8px;align-items:center">
        <input class="color-input" type="color" bind:value={colour1} />
        <input class="color-input" type="color" bind:value={colour2} />
      </div>
    </div>

    <div class="row">
      <div>
        <div class="row-label">Fix green sparks</div>
        <div class="row-hint">
          Every non-zero channel is kept at 32 or above. Below that the three
          dies of each LED are not equally visible and green lights first, so a
          fading animation shows moving green specks instead of a smooth fade.
        </div>
      </div>
      <button
        class="switch"
        class:on={sparkFix}
        aria-label="Fix green sparks"
        onclick={() => (sparkFix = !sparkFix)}
      ></button>
    </div>
  </div>

  <div class="btn-row">
    <button class="btn primary" disabled={busy || !dockOnline} onclick={apply}>
      Apply lighting
    </button>
    <button class="btn" disabled={busy || !dockOnline} onclick={showCat}>
      Cat animation
    </button>
    <button class="btn" disabled={busy || !dockOnline} onclick={showClock}>
      Clock
    </button>
    <button class="btn ghost" disabled={busy || !dockOnline} onclick={lightOff}>
      Light off
    </button>
  </div>
</div>

{#if error}
  <div class="card">
    <div class="card-title">Last error</div>
    <div class="pre">{error}</div>
  </div>
{/if}
