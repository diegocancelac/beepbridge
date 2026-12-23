<script lang="ts">
  import { api, type AppInfo, type Snapshot } from "../lib/api";
  import { t } from "../lib/i18n.svelte";

  let { snap, info }: { snap: Snapshot; info: AppInfo } = $props();

  const needsPermission = $derived(
    snap.backend === "portal" && snap.typing === "unavailable" && snap.reason === "permission_missing",
  );
  const uinputProblem = $derived(
    snap.backend === "uinput" &&
      snap.typing === "unavailable" &&
      (snap.reason === "permission_missing" || snap.reason === "injection_unavailable"),
  );
  const macPermission = $derived(
    snap.backend === "macos" && snap.typing === "unavailable" && snap.reason === "permission_missing",
  );
  const noBackend = $derived(
    snap.backend !== "uinput" && snap.typing === "unavailable" && snap.reason === "injection_unavailable",
  );
  // macOS holds a write to Documents until its permission dialog is answered.
  const logErrorKey = $derived(
    snap.backend === "macos" && snap.scan_log.error?.kind === "not_responding"
      ? "log.error.not_responding_macos"
      : `log.error.${snap.scan_log.error?.kind}`,
  );
  // Numbered before 73-seat-late.rules: the uaccess tag is applied there.
  const rule = `KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"`;
</script>

{#if snap.scan_log.error}
  <section class="card error" role="alert">
    <h2><span aria-hidden="true">✕</span> {t("log.banner_title")}</h2>
    <p>{t(logErrorKey)} {t("log.banner_text", { n: snap.scan_log.pending })}</p>
    <p class="muted mono path">{snap.scan_log.folder}</p>
    {#if snap.scan_log.error.detail}<p class="muted">{snap.scan_log.error.detail}</p>{/if}
    <div class="row">
      <button class="primary" onclick={() => void api.retryScanLog()}>{t("log.retry")}</button>
      <button onclick={() => void api.chooseScanLogFolder()}>{t("log.choose")}</button>
      <button onclick={() => void api.openScanLogFolder().catch(() => {})}>{t("log.open")}</button>
    </div>
  </section>
{/if}

{#if uinputProblem}
  <section class="card attention" role="alert">
    <h2>⚠ {t("check.uinput.title")}</h2>
    <p>{t("check.uinput.text")}</p>
    <ol>
      <li>{t("check.uinput.step_rule")}<pre>/etc/udev/rules.d/70-beepbridge.rules

{rule}</pre></li>
      <li>{t("check.uinput.step_reload")}<pre>sudo udevadm control --reload
sudo modprobe uinput
sudo udevadm trigger --name-match=uinput</pre></li>
      <li>{t("check.uinput.step_boot")}<pre>echo uinput | sudo tee /etc/modules-load.d/uinput.conf</pre></li>
    </ol>
    <p class="muted">{t("check.uinput.group")}</p>
    <button class="primary" onclick={() => void api.prepareInjector()}>{t("check.uinput.button")}</button>
  </section>
{:else if macPermission}
  <section class="card attention" role="alert">
    <h2>⚠ {t("check.macos.title")}</h2>
    <p>{t("check.macos.text")}</p>
    <ol>
      <li>{t("check.macos.step_open")}</li>
      <li>{t("check.macos.step_enable")}</li>
      <li>{t("check.macos.step_update")}</li>
    </ol>
    <p class="muted">{t("check.macos.network")}</p>
    <button class="primary" onclick={() => void api.prepareInjector()}>{t("check.macos.button")}</button>
  </section>
{:else if needsPermission}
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

<style>
  .path {
    word-break: break-all;
  }
</style>
