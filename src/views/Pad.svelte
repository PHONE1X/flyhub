<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { i18n } from "../lib/i18n.svelte";

  let { notify, padOnline } = $props<{
    notify: (t: string, k?: "ok" | "err" | "") => void;
    padOnline: boolean;
  }>();
  const t = i18n.t;

  type Status = {
    firmware: string;
    battery: number;
    charging: boolean;
    percent: number;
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
      notify(t("pad.keptXinput"), "ok");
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
      await invoke("pad_rumble_test", { gripL: 120, gripR: 120, trigL: 90, trigR: 90 });
      notify(t("pad.rumbleSent"), "ok");
    } catch (e) {
      notify(String(e), "err");
    } finally {
      busy = false;
    }
  }

  async function keepAwake() {
    busy = true;
    try {
      await invoke("pad_sleep_set", { value: 0 });
      notify(t("pad.awakeSet"), "ok");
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
        ? t("pad.charging")
        : `${status.battery}/6 · ~${status.percent}%`
      : "—",
  );
</script>

<div class="page-head">
  <div>
    <h1>{t("pad.title")}</h1>
    <div class="sub">{t("pad.sub")}</div>
  </div>
  <span class="pill" class:ok={padOnline} class:err={!padOnline}>
    {padOnline ? t("common.connected") : t("common.notFound")}
  </span>
</div>

<div class="grid-3">
  <div class="stat">
    <span class="stat-label">{t("pad.firmware")}</span>
    <span class="stat-value">{status?.firmware || "—"}</span>
  </div>
  <div class="stat">
    <span class="stat-label">{t("pad.battery")}</span>
    <span class="stat-value">{batteryText}</span>
  </div>
  <div class="stat">
    <span class="stat-label">{t("pad.triggers")}</span>
    <span class="stat-value">{t("pad.motorsCount")}</span>
  </div>
</div>

<div class="card" style="margin-top:14px">
  <div class="card-title">{t("pad.inputMode")}</div>
  <div class="card-hint">{t("pad.inputModeHint")}</div>
  <div class="btn-row">
    <button class="btn primary" disabled={busy || !padOnline} onclick={assertXinput}>
      {t("pad.keepXinput")}
    </button>
    <button class="btn" disabled={busy} onclick={refresh}>{t("common.refresh")}</button>
    <button class="btn" disabled={busy || !padOnline} onclick={testRumble}>
      {t("pad.testRumble")}
    </button>
  </div>
</div>

<div class="card">
  <div class="card-title">{t("pad.sleep")}</div>
  <div class="card-hint">{t("pad.sleepHint")}</div>
  <div class="btn-row">
    <button class="btn" disabled={busy || !padOnline} onclick={keepAwake}>
      {t("pad.keepAwake")}
    </button>
  </div>
</div>

<div class="card">
  <div class="card-title">{t("pad.motors")}</div>
  <div class="card-hint">{t("pad.motorsHint")}</div>
</div>

{#if error}
  <div class="card">
    <div class="card-title">{t("common.lastError")}</div>
    <div class="pre">{error}</div>
  </div>
{/if}
