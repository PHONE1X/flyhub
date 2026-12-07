<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  let { notify, padOnline } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
    padOnline: boolean;
  }>();

  // Four independent values, so each motor can be checked on its own — which is
  // how you find out that "the triggers do nothing" was a dead motor, not a bad
  // setting.
  let gripL = $state(180);
  let gripR = $state(180);
  let trigL = $state(120);
  let trigR = $state(120);
  let spinning = false;

  async function send() {
    spinning = true;
    try {
      await invoke("pad_rumble_test", {
        gripL,
        gripR,
        trigL,
        trigR,
      });
      notify("Frame sent", "ok");
    } catch (e) {
      notify(String(e), "err");
    } finally {
      spinning = false;
    }
  }

  async function only(motor: "gripL" | "gripR" | "trigL" | "trigR") {
    const base = { gripL: 0, gripR: 0, trigL: 0, trigR: 0 };
    const value = { gripL, gripR, trigL, trigR }[motor];
    try {
      await invoke("pad_rumble_test", { ...base, [motor]: value });
      notify(`Only ${motor}`, "ok");
    } catch (e) {
      notify(String(e), "err");
    }
  }
</script>

<div class="page-head">
  <div>
    <h1>Rumble lab</h1>
    <div class="sub">Check each of the four motors on its own</div>
  </div>
</div>

<div class="card">
  <div class="card-title">One motor at a time</div>
  <div class="card-hint">
    Useful when a trigger feels dead: this tells you whether the motor is silent
    or the setting is. The two grip motors are what a game normally drives; the
    trigger motors are what the app adds.
  </div>

  <div class="slider-row">
    <span class="slider-label">Left grip</span>
    <input type="range" min="0" max="255" bind:value={gripL} />
    <span class="slider-value">{gripL}</span>
  </div>
  <div class="slider-row">
    <span class="slider-label">Right grip</span>
    <input type="range" min="0" max="255" bind:value={gripR} />
    <span class="slider-value">{gripR}</span>
  </div>
  <div class="slider-row">
    <span class="slider-label">Left trigger</span>
    <input type="range" min="0" max="255" bind:value={trigL} />
    <span class="slider-value">{trigL}</span>
  </div>
  <div class="slider-row">
    <span class="slider-label">Right trigger</span>
    <input type="range" min="0" max="255" bind:value={trigR} />
    <span class="slider-value">{trigR}</span>
  </div>

  <div class="btn-row">
    <button class="btn primary" disabled={spinning || !padOnline} onclick={send}>
      Send all four
    </button>
    <button class="btn" disabled={!padOnline} onclick={() => only("gripL")}>
      Only left grip
    </button>
    <button class="btn" disabled={!padOnline} onclick={() => only("gripR")}>
      Only right grip
    </button>
    <button class="btn" disabled={!padOnline} onclick={() => only("trigL")}>
      Only left trigger
    </button>
    <button class="btn" disabled={!padOnline} onclick={() => only("trigR")}>
      Only right trigger
    </button>
  </div>
</div>

<div class="card">
  <div class="card-title">Why the triggers used to rattle</div>
  <div class="card-hint">
    A trigger motor that runs while the trigger is released shakes a loose piece
    of plastic, and that is the grainy rattle. The fix on the Triggers page is the
    "released trigger" slider: at zero the motor is silent until your finger
    lands on the trigger, and from there it ramps with the pull.
  </div>
</div>
