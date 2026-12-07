<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  type DeviceInfo = {
    path: string;
    product: string;
    product_id: number;
    kind: string;
  };

  let devices = $state<DeviceInfo[]>([]);

  async function refresh() {
    try {
      devices = await invoke<DeviceInfo[]>("devices");
    } catch {
      devices = [];
    }
  }

  onMount(refresh);
</script>

<div class="page-head">
  <div>
    <h1>About</h1>
    <div class="sub">FlyHub 0.1.0 — open source, MIT</div>
  </div>
</div>

<div class="card">
  <div class="card-title">What it does</div>
  <div class="card-hint" style="line-height:1.55">
    A companion for Flydigi controllers and the CD2 charging dock, built from
    measured hardware rather than a specification. Controller: identity, battery,
    the mode it has to stay in, and the two trigger motors. Dock: the four
    on-device switches, eight lighting effects and a frame uploader for anything
    else. Triggers: the two grips' rumble carried into the triggers, shaped by
    pull depth, with a detent and an impact punch.
  </div>
</div>

<div class="card">
  <div class="card-title">Device protocol</div>
  <div class="card-hint">
    Both devices speak the same <span class="mono">5A A5</span> envelope. The
    controller's vendor collection is usage page <span class="mono">0xFFA0</span>
    and its transport framing comes from the open-source Flydigi community
    (openifydigi / OpenVader); the dock's lighting format and status report were
    read off the wire and out of its firmware.
  </div>
</div>

<div class="card">
  <div class="card-title">Devices seen on this machine</div>
  {#if devices.length === 0}
    <div class="card-hint">Nothing from Flydigi is attached right now.</div>
  {:else}
    {#each devices as d}
      <div class="row">
        <div>
          <div class="row-label">{d.product || "Flydigi device"}</div>
          <div class="row-hint mono">{d.path}</div>
        </div>
        <span class="pill">{d.kind}</span>
      </div>
    {/each}
  {/if}
  <div class="btn-row">
    <button class="btn" onclick={refresh}>Refresh</button>
  </div>
</div>

<div class="card">
  <div class="card-title">Not affiliated</div>
  <div class="card-hint">
    Not made by or endorsed by Flydigi. Names are used to say what the devices
    are. If something breaks your hardware, that is on the risk you took
    installing an unofficial tool — but every command in here was verified on a
    real Vader 5 Pro and CD2 first.
  </div>
</div>
