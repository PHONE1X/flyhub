<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let { notify } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
  }>();

  type Action =
    | { kind: "key"; key: string }
    | { kind: "combo"; keys: string[] }
    | { kind: "media"; key: string }
    | { kind: "mouse"; button: string }
    | { kind: "disabled" };

  type Bind = {
    button: string;
    action: Action;
    when_held: string | null;
    tap_ms: number;
  };

  type RemapSettings = { enabled: boolean; binds: Bind[] };

  // Only what the system actually delivers. The pad's own extra buttons are
  // remapped by its firmware; the app cannot see them without breaking XInput.
  const buttons = [
    "A", "B", "X", "Y", "LB", "RB", "Start", "Select", "Guide",
    "Stick L", "Stick R",
    "D-pad up", "D-pad down", "D-pad left", "D-pad right",
    "LT", "RT",
  ];

  const kindOptions = [
    { id: "key", label: "Key" },
    { id: "combo", label: "Combo" },
    { id: "media", label: "Media" },
    { id: "mouse", label: "Mouse" },
    { id: "disabled", label: "Nothing" },
  ];

  const mediaKeys = [
    "play_pause", "next", "previous", "stop",
    "volume_up", "volume_down", "mute",
  ];

  const mouseButtons = ["left", "right", "middle", "back", "forward", "wheel_up", "wheel_down"];

  let settings = $state<RemapSettings>({ enabled: false, binds: [] });
  let draft = $state<Bind>({
    button: "M1",
    action: { kind: "key", key: "f1" },
    when_held: null,
    tap_ms: 0,
  });
  let busy = $state(false);

  const mediaLabel: Record<string, string> = {
    play_pause: "Play / pause",
    next: "Next track",
    previous: "Previous track",
    stop: "Stop",
    volume_up: "Volume up",
    volume_down: "Volume down",
    mute: "Mute",
  };

  const mouseLabel: Record<string, string> = {
    left: "Left click",
    right: "Right click",
    middle: "Middle click",
    back: "Back button",
    forward: "Forward button",
    wheel_up: "Wheel up",
    wheel_down: "Wheel down",
  };

  async function refresh() {
    try {
      settings = await invoke<RemapSettings>("remap_get");
    } catch (e) {
      notify(String(e), "err");
    }
  }

  async function save() {
    busy = true;
    try {
      await invoke("remap_set", { settings });
      notify("Bindings saved", "ok");
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  async function toggle() {
    settings = { ...settings, enabled: !settings.enabled };
    await save();
  }

  function add() {
    settings = { ...settings, binds: [...settings.binds, { ...draft }] };
    save();
  }

  function remove(index: number) {
    settings = {
      ...settings,
      binds: settings.binds.filter((_, i) => i !== index),
    };
    save();
  }

  function describe(action: Action): string {
    switch (action.kind) {
      case "key":
        return `Key ${action.key}`;
      case "combo":
        return action.keys.join(" + ");
      case "media":
        return mediaLabel[action.key] ?? action.key;
      case "mouse":
        return mouseLabel[action.button] ?? action.button;
      default:
        return "nothing";
    }
  }

  function setKind(kind: string) {
    if (kind === "key") draft.action = { kind: "key", key: "f1" };
    else if (kind === "combo") draft.action = { kind: "combo", keys: ["leftctrl", "c"] };
    else if (kind === "media") draft.action = { kind: "media", key: "play_pause" };
    else if (kind === "mouse") draft.action = { kind: "mouse", button: "left" };
    else draft.action = { kind: "disabled" };
  }

  onMount(refresh);
</script>

<div class="page-head">
  <div>
    <h1>Buttons</h1>
    <div class="sub">Any pad button to any key, media key, mouse click or macro</div>
  </div>
  <span class="pill" class:ok={settings.enabled} class:err={!settings.enabled}>
    {settings.enabled ? "remapping on" : "off"}
  </span>
</div>

<div class="card">
  <div class="card-title">What this can bind</div>
  <div class="card-hint">
    The output is a real keyboard and mouse as far as the system is concerned —
    on Linux through <span class="mono">uinput</span>, on Windows through
    <span class="mono">SendInput</span> — which is why a game sees it and why no
    window needs to be focused. Input is read from the same node a game reads,
    so the pad is never switched into a mode of its own.
    <br /><br />
    Which buttons can be bound is limited by the pad, not by this app: the extra
    ones (M1–M4, C, Z, LM, RM, O) live on a vendor channel that only exists in a
    mode that stops the controller working. So they are bindable only through the
    pad's own built-in remapping, which is what its firmware does with them.
  </div>

  <div class="row">
    <div>
      <div class="row-label">Remapping</div>
      <div class="row-hint">
        Off leaves the pad exactly as it was: every button still reaches the game
        through XInput.
      </div>
    </div>
    <button class="switch" class:on={settings.enabled} aria-label="Remapping" onclick={toggle}></button>
  </div>
</div>

<div class="card">
  <div class="card-title">New binding</div>

  <div class="row">
    <div class="row-label">Button on the pad</div>
    <select bind:value={draft.button}>
      {#each buttons as b}<option value={b}>{b}</option>{/each}
    </select>
  </div>

  <div class="row">
    <div class="row-label">Does</div>
    <select value={draft.action.kind} onchange={(e) => setKind(e.currentTarget.value)}>
      {#each kindOptions as k}<option value={k.id}>{k.label}</option>{/each}
    </select>
  </div>

  {#if draft.action.kind === "key"}
    <div class="row">
      <div>
        <div class="row-label">Key</div>
        <div class="row-hint">
          Names like <span class="mono">f1</span>,
          <span class="mono">space</span>, <span class="mono">leftshift</span>,
          <span class="mono">pageup</span>.
        </div>
      </div>
      <input style="width:180px" bind:value={draft.action.key} />
    </div>
  {:else if draft.action.kind === "combo"}
    <div class="row">
      <div>
        <div class="row-label">Keys</div>
        <div class="row-hint">Separated by commas: <span class="mono">leftctrl, leftshift, s</span>.</div>
      </div>
      <input
        style="width:260px"
        value={draft.action.keys.join(", ")}
        onchange={(e) =>
          (draft.action = {
            kind: "combo",
            keys: e.currentTarget.value.split(",").map((s) => s.trim()).filter(Boolean),
          })}
      />
    </div>
  {:else if draft.action.kind === "media"}
    <div class="row">
      <div class="row-label">Media key</div>
      <select
        value={draft.action.key}
        onchange={(e) => (draft.action = { kind: "media", key: e.currentTarget.value })}
      >
        {#each mediaKeys as mk}<option value={mk}>{mediaLabel[mk]}</option>{/each}
      </select>
    </div>
  {:else if draft.action.kind === "mouse"}
    <div class="row">
      <div class="row-label">Mouse action</div>
      <select
        value={draft.action.button}
        onchange={(e) => (draft.action = { kind: "mouse", button: e.currentTarget.value })}
      >
        {#each mouseButtons as mb}<option value={mb}>{mouseLabel[mb]}</option>{/each}
      </select>
    </div>
  {/if}

  <div class="row">
    <div>
      <div class="row-label">Only while holding</div>
      <div class="row-hint">
        An optional layer button: the binding fires only while it is held. Useful
        for a whole second set of buttons on the same pad.
      </div>
    </div>
    <select bind:value={draft.when_held}>
      <option value={null}>always</option>
      {#each buttons as b}<option value={b}>{b}</option>{/each}
    </select>
  </div>

  <div class="btn-row">
    <button class="btn primary" disabled={busy} onclick={add}>Add binding</button>
  </div>
</div>

<div class="card">
  <div class="card-title">How it reads the pad</div>
  <div class="card-hint">
    The buttons come from the same place a game gets them — the kernel's
    controller node on Linux, XInput on Windows. Nothing switches the pad into a
    special mode, which matters: its raw-data mode (the one that exposes the IMU
    and the extra buttons on the vendor channel) stops the Vader 5 from being a
    controller at all until it is unplugged. Measured, not guessed.
    <br /><br />
    So M1–M4, C, Z, LM, RM and O can be bound only as far as the pad's own
    firmware exposes them — which, with its default remap, is as duplicates of
    the face buttons. The seven bindable buttons on this page are what the system
    actually sees.
  </div>
</div>

<div class="card">
  <div class="card-title">Bindings</div>
  {#if settings.binds.length === 0}
    <div class="card-hint">Nothing bound yet.</div>
  {:else}
    {#each settings.binds as bind, i}
      <div class="row">
        <div>
          <div class="row-label">
            {bind.button}
            {#if bind.when_held}<span class="muted"> while {bind.when_held}</span>{/if}
          </div>
          <div class="row-hint">{describe(bind.action)}</div>
        </div>
        <button class="btn ghost" onclick={() => remove(i)}>Remove</button>
      </div>
    {/each}
  {/if}
</div>

<div class="card">
  <div class="card-title">Linux permission</div>
  <div class="card-hint">
    Typing needs <span class="mono">/dev/uinput</span>. If starting the reader
    fails with a permission message, add yourself to the input group once:
    <span class="mono">sudo usermod -aG input $USER</span>, then log out and back
    in. The installer's udev rule does the same thing.
  </div>
</div>
