<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let { notify } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
  }>();

  type KeyBind = { slot: number; target: number };
  type Profile = {
    slot: number;
    title: string;
    blob: number[];
    writes: number;
    keys?: KeyBind[];
  };

  const slotNames = [
    "A", "B", "X", "Y", "LB", "RB", "LT", "RT", "Select", "Start", "Stick L",
    "Stick R", "D-pad up", "D-pad down", "D-pad left", "D-pad right", "M1", "M2",
    "M3", "M4", "C", "Z", "LM", "RM", "O", "Fn1", "Fn2", "Fn3", "Fn4", "Fn5",
    "Fn6", "Fn7",
  ];

  let profiles = $state<Profile[]>([]);
  let active = $state<number | null>(null);
  let selected = $state(0);
  let targets = $state<[string, number][]>([]);
  let busy = $state(false);
  let error = $state<string | null>(null);

  // Only the extra buttons are remappable through this table; the standard ones
  // are the pad's own hardware map and carry 0xFF in every shipped profile.
  const editable = [16, 17, 18, 19, 20, 21, 22, 23, 24];

  function keysOf(p: Profile): KeyBind[] {
    if (p.keys) return p.keys;
    const blob = p.blob;
    return Array.from({ length: 32 }, (_, i) => ({
      slot: i,
      target: blob[13 + i * 3],
    }));
  }

  function targetOf(p: Profile, slot: number): number {
    return keysOf(p).find((k) => k.slot === slot)?.target ?? 255;
  }

  async function refresh() {
    try {
      profiles = await invoke<Profile[]>("profiles_read");
      active = await invoke<number>("profile_active");
      targets = await invoke<[string, number][]>("profile_keys");
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  async function setKey(slot: number, target: number) {
    const p = profiles.find((x) => x.slot === selected);
    if (!p) return;
    const pos = 13 + slot * 3;
    const blob = [...p.blob];
    blob[pos] = target;
    profiles = profiles.map((x) => (x.slot === selected ? { ...x, blob } : x));
  }

  async function write() {
    const p = profiles.find((x) => x.slot === selected);
    if (!p) return;
    busy = true;
    try {
      await invoke("profile_write", { profile: p });
      notify(`Profile ${p.slot + 1} written to the pad`, "ok");
      await refresh();
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  async function applySlot(slot: number) {
    busy = true;
    try {
      await invoke("profile_apply", { slot });
      notify(`Profile ${slot + 1} is now active`, "ok");
      await refresh();
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  onMount(refresh);
</script>

<div class="page-head">
  <div>
    <h1>Profiles</h1>
    <div class="sub">
      The pad's own remapping — written into the controller, not into this app
    </div>
  </div>
  {#if active !== null}
    <span class="pill ok">active: {active + 1}</span>
  {/if}
</div>

<div class="card">
  <div class="card-title">Why this is the good kind of remapping</div>
  <div class="card-hint">
    A binding written here lives in the pad's flash. It applies with no software
    running, on any OS, and survives a replug — and it is the <b>only</b> way to
    remap M1–M4, C, Z, LM, RM and O, because those buttons never reach the system
    as their own events. Save, unplug, plug into a console or another computer:
    the layout goes with the controller.
  </div>
</div>

<div class="card">
  <div class="card-title">Slots</div>
  <div class="mode-grid">
    {#each profiles as p}
      <button
        class="mode"
        class:active={selected === p.slot}
        onclick={() => (selected = p.slot)}
      >
        {p.title || `Profile ${p.slot + 1}`}
        {#if active === p.slot}<span class="muted"> · live</span>{/if}
      </button>
    {/each}
  </div>
  {#if profiles.length}
    <div class="btn-row">
      <button class="btn" disabled={busy} onclick={() => applySlot(selected)}>
        Make this slot active
      </button>
    </div>
  {/if}
</div>

{#if profiles.find((p) => p.slot === selected)}
  <div class="card">
    <div class="card-title">Button remapping</div>
    <div class="card-hint">
      The nine buttons below are the ones that only exist on the pad. Everything
      else reaches the system directly and is remapped by games or by the app.
    </div>

    {#each editable as slot}
      <div class="row">
        <div class="row-label">{slotNames[slot]}</div>
        <select
          value={targetOf(profiles.find((p) => p.slot === selected)!, slot)}
          onchange={(e) => setKey(slot, Number(e.currentTarget.value))}
        >
          {#each targets as [name, value]}
            <option value={value}>{name}</option>
          {/each}
        </select>
      </div>
    {/each}

    <div class="btn-row">
      <button class="btn primary" disabled={busy} onclick={write}>
        Write to the pad
      </button>
      <button class="btn" disabled={busy} onclick={refresh}>Discard, re-read</button>
    </div>
  </div>
{/if}

<div class="card">
  <div class="card-title">Sleep</div>
  <div class="card-hint">
    The controller powers itself off after a period of not being used, and while
    it sleeps it is not on the USB bus at all — nothing can talk to it, not even
    to wake it. Turning sleep off keeps it available for long sessions; a button
    press always works if you would rather keep it on.
  </div>
  <div class="btn-row">
    <button
      class="btn"
      disabled={busy}
      onclick={async () => {
        try {
          await invoke("pad_sleep_set", { value: 0 });
          notify("Sleep disabled", "ok");
        } catch (e) {
          notify(String(e), "err");
        }
      }}
    >
      Keep the pad awake
    </button>
    <button
      class="btn"
      disabled={busy}
      onclick={async () => {
        try {
          await invoke("pad_sleep_set", { value: 30 });
          notify("Sleep after 30", "ok");
        } catch (e) {
          notify(String(e), "err");
        }
      }}
    >
      Sleep after 30
    </button>
  </div>
</div>

{#if error}
  <div class="card">
    <div class="card-title">Last error</div>
    <div class="pre">{error}</div>
  </div>
{/if}
