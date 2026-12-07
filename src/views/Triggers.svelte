<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let { notify, padOnline } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
    padOnline: boolean;
  }>();

  type Settings = {
    enabled: boolean;
    gain: number;
    cross: number;
    floor: number;
    rest: number;
    full: number;
    idle: number;
    touch: number;
    click_at: number;
    click_level: number;
    click_ms: number;
    accent_jump: number;
    accent_ms: number;
  };

  type Stats = {
    running: boolean;
    enabled: boolean;
    platform: string;
    stats: {
      frames: number;
      events: number;
      source: string;
      source_ok: boolean;
      last_error: string | null;
    };
  };

  const defaults: Settings = {
    enabled: true,
    gain: 1.0,
    cross: 0.6,
    floor: 4,
    rest: 6,
    full: 150,
    idle: 0,
    touch: 0.45,
    click_at: 150,
    click_level: 220,
    click_ms: 22,
    accent_jump: 70,
    accent_ms: 60,
  };

  let settings = $state<Settings>({ ...defaults });
  let engine = $state<Stats | null>(null);
  let busy = $state(false);
  let loaded = $state(false);

  async function refresh() {
    try {
      const s = await invoke<Settings>("triggers_get");
      settings = { ...defaults, ...s };
      engine = await invoke<Stats>("triggers_stats");
      loaded = true;
    } catch (e) {
      notify(String(e), "err");
    }
  }

  async function apply() {
    busy = true;
    try {
      await invoke("triggers_set", {
        settings,
        enabled: settings.enabled,
      });
      notify("Trigger settings applied", "ok");
      engine = await invoke<Stats>("triggers_stats");
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  async function testTriggers(level: number) {
    busy = true;
    try {
      await invoke("triggers_rumble_test", {
        gripL: level,
        gripR: level,
        trigL: level,
        trigR: level,
      });
      notify("Test frame sent", "ok");
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  function presets() {
    settings = { ...defaults };
    apply();
  }

  function racing() {
    // Gas and brake get the whole level from the first millimetre — waiting for
    // half a pull is right for a trigger, wrong for a pedal.
    settings = {
      ...defaults,
      touch: 0.85,
      full: 90,
      click_at: 0,
    };
    apply();
  }

  function shooter() {
    // A clear detent and an impact punch: the two things that make a trigger
    // read as a mechanism in an action game.
    settings = {
      ...defaults,
      touch: 0.4,
      full: 160,
      click_at: 140,
      click_level: 235,
      accent_jump: 60,
    };
    apply();
  }

  function quiet() {
    // Nothing when released, gentle throughout: for games where the rattle is
    // the only thing the trigger does.
    settings = { ...defaults, idle: 0, touch: 0.25, gain: 0.8 };
    apply();
  }

  onMount(refresh);

  let pct = (v: number) => Math.round(v * 100);
</script>

<div class="page-head">
  <div>
    <h1>Adaptive triggers</h1>
    <div class="sub">
      The trigger motors follow the grips, shaped by how far the trigger is pulled
    </div>
  </div>
  <span class="pill" class:ok={engine?.running} class:err={!engine?.running}>
    {engine?.running ? "engine running" : "engine stopped"}
  </span>
</div>

<div class="card">
  <div class="card-title">What this is, honestly</div>
  <div class="card-hint">
    These are rumble motors, not force triggers: nothing pushes back on your
    finger the way a DualSense does. What they can do is carry the grips'
    vibration into the triggers, get stronger the deeper you pull, click like a
    mechanism a little past halfway, and punch on an impact — which is most of
    what makes a trigger feel alive.
  </div>
</div>

<div class="card">
  <div class="row">
    <div>
      <div class="row-label">Trigger rumble</div>
      <div class="row-hint">
        Off: the triggers stay silent and only the grips rumble.
      </div>
    </div>
    <button
      class="switch"
      class:on={settings.enabled}
      aria-label="Trigger rumble"
      onclick={() => ((settings.enabled = !settings.enabled), apply())}
    ></button>
  </div>

  <div class="slider-row">
    <span class="slider-label">Strength</span>
    <input type="range" min="0.3" max="1.6" step="0.05" bind:value={settings.gain} />
    <span class="slider-value">{pct(settings.gain)}%</span>
  </div>

  <div class="slider-row">
    <span class="slider-label">Wake at a light touch</span>
    <input type="range" min="0" max="1" step="0.05" bind:value={settings.touch} />
    <span class="slider-value">{pct(settings.touch)}%</span>
  </div>

  <div class="slider-row">
    <span class="slider-label">Full strength at depth</span>
    <input type="range" min="20" max="255" bind:value={settings.full} />
    <span class="slider-value">{settings.full}</span>
  </div>

  <div class="slider-row">
    <span class="slider-label">Released trigger (the rattle)</span>
    <input type="range" min="0" max="1" step="0.05" bind:value={settings.idle} />
    <span class="slider-value">{pct(settings.idle)}%</span>
  </div>

  <div class="row">
    <div>
      <div class="row-label">Detent click</div>
      <div class="row-hint">
        A short hard buzz when the trigger passes the depth below — the feel of a
        mechanism catching. Only fires while a game is vibrating, so menus are
        quiet.
      </div>
    </div>
    <button
      class="switch"
      class:on={settings.click_at > 0}
      aria-label="Detent click"
      onclick={() => ((settings.click_at = settings.click_at ? 0 : 150), apply())}
    ></button>
  </div>

  {#if settings.click_at > 0}
    <div class="slider-row">
      <span class="slider-label">Click at depth</span>
      <input type="range" min="30" max="240" bind:value={settings.click_at} />
      <span class="slider-value">{settings.click_at}</span>
    </div>
    <div class="slider-row">
      <span class="slider-label">Click strength</span>
      <input type="range" min="0" max="255" bind:value={settings.click_level} />
      <span class="slider-value">{settings.click_level}</span>
    </div>
  {/if}

  <div class="slider-row">
    <span class="slider-label">Impact punch</span>
    <input type="range" min="0" max="200" bind:value={settings.accent_jump} />
    <span class="slider-value">{settings.accent_jump}</span>
  </div>

  <div class="btn-row">
    <button class="btn primary" disabled={busy} onclick={apply}>
      Apply
    </button>
    <button class="btn" disabled={busy} onclick={() => testTriggers(200)}>
      Test: full
    </button>
    <button class="btn disabled={busy}" onclick={() => testTriggers(90)}>
      Test: light
    </button>
  </div>

  <div class="tag-row">
    <button class="pill" onclick={presets}>Default</button>
    <button class="pill" onclick={shooter}>Shooter</button>
    <button class="pill" onclick={racing}>Racing</button>
    <button class="pill" onclick={quiet}>Quiet</button>
  </div>
</div>

<div class="card">
  <div class="card-title">Engine</div>
  <div class="card-hint">
    {#if engine?.platform === "Windows"}
      On Windows the levels come from a virtual Xbox 360 pad: the game talks to
      it, this app hears the rumble and forwards it to the real controller. That
      needs the ViGEmBus driver, and HidHide to keep games from seeing the real
      pad twice.
    {:else}
      On Linux the levels come from a probe on the kernel's controller driver, so
      nothing sits between the game and the pad. It runs in a small root service;
      the interface only sends it settings.
    {/if}
  </div>

  {#if engine}
    <div class="grid-3" style="margin-top:12px">
      <div class="stat">
        <span class="stat-label">Frames out</span>
        <span class="stat-value">{engine.stats.frames}</span>
      </div>
      <div class="stat">
        <span class="stat-label">Game events</span>
        <span class="stat-value">{engine.stats.events}</span>
      </div>
      <div class="stat">
        <span class="stat-label">Source</span>
        <span class="stat-value" style="font-size:12px">
          {engine.stats.source_ok ? "ok" : "down"}
        </span>
      </div>
    </div>
    {#if engine.stats.last_error}
      <div class="pre" style="margin-top:10px">{engine.stats.last_error}</div>
    {/if}
  {/if}
</div>
