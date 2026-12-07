<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  let { notify, padOnline } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
    padOnline: boolean;
  }>();

  type Status = {
    firmware: string;
    battery: number;
    charging: boolean;
  };

  let status = $state<Status | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function refresh() {
    try {
      status = await invoke<Status>("pad_status");
      error = null;
    } catch (e) {
      error = String(e);
      status = null;
    }
  }

  async function assertXinput() {
    busy = true;
    try {
      await invoke("pad_assert_xinput");
      notify("Controller kept in XInput mode", "ok");
      await refresh();
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  async function testRumble() {
    busy = true;
    try {
      await invoke("pad_rumble_test", {
        gripL: 120,
        gripR: 120,
        trigL: 90,
        trigR: 90,
      });
      notify("Sent a rumble frame to all four motors", "ok");
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  $effect(() => {
    if (padOnline) refresh();
  });

  let batteryText = $derived(
    status
      ? status.charging
        ? "charging"
        : `${status.battery}/6`
      : "—"
  );
</script>

<div class="page-head">
  <div>
    <h1>Controller</h1>
    <div class="sub">
      Flydigi Vader 5 Pro — identity, mode and a rumble check
    </div>
  </div>
  <span class="pill" class:ok={padOnline} class:err={!padOnline}>
    {padOnline ? "connected" : "not found"}
  </span>
</div>

<div class="grid-3">
  <div class="stat">
    <span class="stat-label">Firmware</span>
    <span class="stat-value">{status?.firmware || "—"}</span>
  </div>
  <div class="stat">
    <span class="stat-label">Battery</span>
    <span class="stat-value">{batteryText}</span>
  </div>
  <div class="stat">
    <span class="stat-label">Triggers</span>
    <span class="stat-value">2 motors</span>
  </div>
</div>

<div class="card" style="margin-top:14px">
  <div class="card-title">Input mode</div>
  <div class="card-hint">
    The controller has to stay in XInput mode, otherwise Steam or reWASD takes
    the buttons first and the system sees nothing. FlyHub asserts the mode when
    the controller connects; press the button if something else took it over.
  </div>
  <div class="btn-row">
    <button class="btn primary" disabled={busy || !padOnline} onclick={assertXinput}>
      Keep in XInput mode
    </button>
    <button class="btn" disabled={busy} onclick={refresh}>Refresh</button>
    <button class="btn" disabled={busy || !padOnline} onclick={testRumble}>
      Test rumble
    </button>
  </div>
</div>

<div class="card">
  <div class="card-title">What the four motors are</div>
  <div class="card-hint">
    Two motors sit in the grips — the heavy one on the left, the light one on the
    right, and those are the only two a game can address through XInput. Two more
    sit in the triggers and are normally silent. The Triggers page makes them
    follow the grips, shaped by how far the trigger is pulled.
  </div>
</div>

{#if error}
  <div class="card">
    <div class="card-title">Last error</div>
    <div class="pre">{error}</div>
  </div>
{/if}
