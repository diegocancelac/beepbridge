<script lang="ts">
  import { api, type AppInfo, type Snapshot } from "../lib/api";
  import { t } from "../lib/i18n.svelte";

  let { snap, info }: { snap: Snapshot; info: AppInfo } = $props();

  const needsPermission = $derived(
    snap.backend === "portal" && snap.typing === "unavailable" && snap.reason === "permission_missing",
  );
  const noBackend = $derived(snap.typing === "unavailable" && snap.reason === "injection_unavailable");
</script>

{#if needsPermission}
  <section class="card attention" role="alert">
    <h2>⚠ {t("check.wayland.title")}</h2>
    <p>{t("check.wayland.text")}</p>
    <button class="primary" onclick={() => void api.prepareInjector()}>{t("check.wayland.button")}</button>
  </section>
{:else if noBackend}
  <section class="card error" role="alert">
    <h2>✕ {t("check.unavailable.title")}</h2>
    <p>{t("check.unavailable.text")}</p>
  </section>
{/if}

{#if !info.tray_available}
  <section class="card attention">
    <h2>⚠ {t("check.tray.title")}</h2>
    <p>{t("check.tray.text")}</p>
  </section>
{/if}
