<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let { notify } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
  }>();

  type MotionSettings = {
    enabled: boolean;
    gyro_scale: number;
    accel_per_g: number;
    auto_calibrate: boolean;
    max_dps: number;
    invert: boolean[];
  };

  type Live = {
    input: {
      sample: { gyro: number[]; accel: number[] };
      sticks: { lx: number; ly: number; rx: number; ry: number };
    } | null;
    pressed: string[];
  };

  type MotionStatus = {
    status: {
      running: boolean;
      test_mode: boolean;
      reports: number;
      dsu_clients: number;
      last_error: string | null;
      pad: string | null;
    };
    live: Live;
    settings: MotionSettings;
    dsu_port: number;
  };

  let settings = $state<MotionSettings>({
    enabled: false,
    gyro_scale: 0.05,
    accel_per_g: 4096,
    auto_calibrate: true,
    max_dps: 2000,
    invert: [true, false, false],
  });
  let live = $state<MotionStatus | null>(null);
  let busy = $state(false);

  async function refresh() {
    try {
      live = await invoke<MotionStatus>("motion_status");
      settings = live.settings;
    } catch (e) {
      notify(String(e), "err");
    }
  }

  async function apply() {
    busy = true;
    try {
      await invoke("motion_set", { settings });
      notify("Motion settings saved", "ok");
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    refresh();
    const timer = setInterval(refresh, 600);
    return () => clearInterval(timer);
  });

  let gyro = $derived(live?.live?.input?.sample.gyro ?? [0, 0, 0]);
  let accel = $derived(live?.live?.input?.sample.accel ?? [0, 0, 0]);
  let dps = $derived(gyro.map((v) => Math.round(v * settings.gyro_scale)));
</script>

<div class="page-head">
  <div>
    <h1>Gyroscope</h1>
    <div class="sub">Why this one is not shipped, and what it would take</div>
  </div>
  <span class="pill err">not available on this firmware</span>
</div>

<div class="card">
  <div class="card-title">The short version</div>
  <div class="card-hint" style="line-height:1.6">
    The gyroscope works. I read it off the pad: 375 reports a second, one g on the
    vertical axis with the controller flat, sensible numbers when it turns. What
    does <b>not</b> work is getting at it without breaking the controller.
  </div>
</div>

<div class="card">
  <div class="card-title">Why</div>
  <div class="card-hint" style="line-height:1.6">
    The motion sensor and the pad's extra buttons (M1–M4, C, Z, LM, RM, O) live on
    a second channel that the kernel's controller driver does not read. To switch
    that channel on, the pad has to be put into its raw-data mode.<br /><br />
    On a Vader 5 Pro, that mode <b>stops it being a controller</b>. Measured on
    this unit: with raw data on, the pad sends motion and an all-zero button
    word, while the XInput node delivers no key events at all — no sticks, no
    buttons — and Steam loses the pad entirely until it is unplugged. That is the
    exact failure that had you replugging it earlier today. The documentation
    that suggests the two coexist was measured on an Apex 5, where they do.
  </div>
</div>

<div class="card">
  <div class="card-title">What it would take</div>
  <div class="card-hint" style="line-height:1.6">
    One of two things, and both are real work rather than a switch:<br /><br />
    <b>1. A kernel driver.</b> A small HID driver that talks to the vendor
    interface and republishes the pad — buttons, sticks, triggers, motion — as a
    single input device. That is what the community's <span class="mono">vader5d</span>
    project does, and it is the right answer: the mode switch stops mattering
    because the driver owns both channels. It needs a build and a module load, so
    it is a Linux-only path.<br /><br />
    <b>2. Reverse the vendor input format on Windows.</b> There it can be done
    without a driver, but only by taking the pad over completely, which the
    driver above already does properly.
  </div>
</div>

<div class="card">
  <div class="card-title">What is here instead</div>
  <div class="card-hint">
    The settings are stored and the maths is written and tested —
    <span class="mono">gyro_scale</span> in degrees per second per raw unit,
    gravity from the accelerometer, axis inversion per player, and a DSU
    (Cemuhook) server that emulators and Steam's gyro read. All of it is behind
    this page so that the day a driver exists, it is a data source swap and not a
    rewrite.
  </div>
  <div class="btn-row">
    <button class="btn" onclick={() => invoke("motion_get").then(refresh)}>
      Re-read stored settings
    </button>
  </div>
</div>

<div class="card">
  <div class="card-title">Stored settings</div>
  <div class="grid-3">
    <div class="stat">
      <span class="stat-label">Gyro scale</span>
      <span class="stat-value">{settings.gyro_scale}×</span>
    </div>
    <div class="stat">
      <span class="stat-label">Raw per g</span>
      <span class="stat-value">{settings.accel_per_g}</span>
    </div>
    <div class="stat">
      <span class="stat-label">Max °/s</span>
      <span class="stat-value">{settings.max_dps}</span>
    </div>
  </div>
</div>
