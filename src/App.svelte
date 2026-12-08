<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { i18n } from "./lib/i18n.svelte";

  import Pad from "./views/Pad.svelte";
  import Dock from "./views/Dock.svelte";
  import Motion from "./views/Motion.svelte";
  import Buttons from "./views/Buttons.svelte";
  import PadLight from "./views/PadLight.svelte";
  import Profiles from "./views/Profiles.svelte";
  import Triggers from "./views/Triggers.svelte";
  import RumbleLab from "./views/RumbleLab.svelte";
  import About from "./views/About.svelte";

  type Tab = "pad" | "dock" | "profiles" | "motion" | "buttons" | "light" | "triggers" | "lab" | "about";

  let tab: Tab = $state("pad");
  let padOnline = $state(false);
  let dockOnline = $state(false);
  let toast = $state<{ text: string; kind: "ok" | "err" | "" } | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  export function notify(text: string, kind: "ok" | "err" | "" = "") {
    toast = { text, kind };
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = null), 4200);
  }

  const tabs = $derived([
    { id: "pad" as Tab, label: i18n.t("nav.pad"), icon: "🎮" },
    { id: "motion" as Tab, label: i18n.t("nav.motion"), icon: "🌀" },
    { id: "buttons" as Tab, label: i18n.t("nav.buttons"), icon: "⌨" },
    { id: "profiles" as Tab, label: i18n.t("nav.profiles"), icon: "🎛" },
    { id: "light" as Tab, label: i18n.t("nav.light"), icon: "🅾" },
    { id: "dock" as Tab, label: i18n.t("nav.dock"), icon: "💡" },
    { id: "triggers" as Tab, label: i18n.t("nav.triggers"), icon: "⚡" },
    { id: "lab" as Tab, label: i18n.t("nav.lab"), icon: "🎚" },
    { id: "about" as Tab, label: i18n.t("nav.about"), icon: "ⓘ" },
  ]);

  async function refreshDevices() {
    try {
      const list = await invoke<{ kind: string }[]>("devices");
      padOnline = list.some((d) => d.kind === "pad");
      dockOnline = list.some((d) => d.kind === "dock");
    } catch {
      padOnline = false;
      dockOnline = false;
    }
  }

  onMount(() => {
    refreshDevices();
    const timer = setInterval(refreshDevices, 4000);
    let unlisten: (() => void) | undefined;
    listen("dock-upload-done", (e) =>
      notify(`Lighting uploaded (${e.payload} packets)`, "ok")
    ).then((u) => (unlisten = u));
    return () => {
      clearInterval(timer);
      unlisten?.();
    };
  });
</script>

<div class="app">
  <aside class="sidebar">
    <div class="brand">
      <div class="brand-mark">F</div>
      <div>
        <div class="brand-name">FlyHub</div>
        <div class="brand-sub">{i18n.t("app.tagline")}</div>
      </div>
    </div>

    {#each tabs as t}
      <button
        class="nav-item"
        class:active={tab === t.id}
        onclick={() => (tab = t.id)}
      >
        <span class="nav-icon">{t.icon}</span>
        {t.label}
      </button>
    {/each}

    <div class="nav-spacer"></div>

    <div class="device-chip">
      <span><span class="dot" class:on={padOnline}></span> {i18n.t("nav.pad")}</span>
      <span><span class="dot" class:on={dockOnline}></span> {i18n.t("nav.dock")}</span>
      <button
        class="lang-toggle"
        onclick={() => i18n.set(i18n.lang === "ru" ? "en" : "ru")}
        title={i18n.t("common.language")}
      >{i18n.lang === "ru" ? "EN" : "RU"}</button>
    </div>
  </aside>

  <main class="main">
    {#if tab === "pad"}
      <Pad {notify} {padOnline} />
    {:else if tab === "dock"}
      <Dock {notify} {dockOnline} />
    {:else if tab === "motion"}
      <Motion {notify} />
    {:else if tab === "buttons"}
      <Buttons {notify} />
    {:else if tab === "light"}
      <PadLight {notify} />
    {:else if tab === "profiles"}
      <Profiles {notify} />
    {:else if tab === "triggers"}
      <Triggers {notify} {padOnline} />
    {:else if tab === "lab"}
      <RumbleLab {notify} {padOnline} />
    {:else}
      <About />
    {/if}
  </main>
</div>

{#if toast}
  <div class="toast {toast.kind}">{toast.text}</div>
{/if}
