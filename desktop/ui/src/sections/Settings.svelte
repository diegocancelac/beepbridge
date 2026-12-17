<script lang="ts">
  import { untrack } from "svelte";
  import { api, type Settings, type Snapshot } from "../lib/api";
  import { t } from "../lib/i18n.svelte";

  let { snap }: { snap: Snapshot } = $props();
  // Edited copy; the live snapshot keeps refreshing underneath while the form is open.
  let draft = $state<Settings>(untrack(() => structuredClone($state.snapshot(snap.settings))));
  let saved = $state(false);

  async function save(): Promise<void> {
    await api.saveSettings($state.snapshot(draft));
    saved = true;
    setTimeout(() => (saved = false), 2000);
  }

  const isLinux = $derived(
    snap.backend === "portal" || snap.backend === "x11" || snap.backend === "uinput" || snap.wayland,
  );
  let detected = $state("");
  $effect(() => {
    if (isLinux) void api.detectedLayout().then((l) => (detected = l));
  });
</script>

<form
  onsubmit={(e) => {
    e.preventDefault();
    void save();
  }}
>
  <section class="card">
    <h2>{t("settings.general")}</h2>
    <label class="field"
      >{t("settings.language")}
      <select bind:value={draft.language}>
        <option value="system">{t("settings.language.system")}</option>
        <option value="en">English</option>
        <option value="es">Español</option>
      </select>
    </label>
    <label class="field"
      >{t("settings.theme")}
      <select bind:value={draft.theme}>
        <option value="system">{t("settings.theme.system")}</option>
        <option value="light">{t("settings.theme.light")}</option>
        <option value="dark">{t("settings.theme.dark")}</option>
      </select>
    </label>
    <label class="field"
      >{t("settings.pc_name")}
      <input bind:value={draft.pc_name} maxlength="64" placeholder={t("settings.pc_name_placeholder")} />
    </label>
  </section>

  <section class="card">
    <h2>{t("settings.network")}</h2>
    <label class="field"
      >{t("settings.port")}
      <input type="number" min="1024" max="65535" bind:value={draft.port} />
      <span class="muted">{t("settings.port_help")}</span>
    </label>
    <label class="check"><input type="checkbox" bind:checked={draft.mdns} /> {t("settings.mdns")}</label>
    <label class="check"
      ><input type="checkbox" bind:checked={draft.allow_public} />
      <span>{t("settings.allow_public")}<br /><span class="muted">{t("settings.allow_public_help")}</span></span>
    </label>
  </section>

  <section class="card">
    <h2>{t("settings.typing")}</h2>
    <label class="field"
      >{t("settings.char_delay")}
      <input type="number" min="0" max="50" bind:value={draft.char_delay_ms} />
    </label>
    <label class="field"
      >{t("settings.scan_delay")}
      <input type="number" min="0" max="5000" bind:value={draft.scan_delay_ms} />
    </label>
    <label class="field"
      >{t("settings.countdown")}
      <input type="number" min="3" max="15" bind:value={draft.backlog_countdown_s} />
      <span class="muted">{t("settings.countdown_help")}</span>
    </label>
    {#if isLinux}
      <label class="field"
        >{t("settings.linux_backend")}
        <select bind:value={draft.linux_backend}>
          <option value="auto">{t("settings.linux_backend.auto")}</option>
          <option value="x11">{t("settings.linux_backend.x11")}</option>
          <option value="portal">{t("settings.linux_backend.portal")}</option>
          <option value="uinput">{t("settings.linux_backend.uinput")}</option>
        </select>
        <span class="muted">{t("settings.linux_backend_help")}</span>
      </label>
      {#if draft.linux_backend === "uinput"}
        <p class="muted">{t("settings.uinput_help")}</p>
        <label class="field"
          >{t("settings.uinput_layout")}
          <input type="text" maxlength="32" placeholder={detected} bind:value={draft.uinput_layout} />
        </label>
        <label class="field"
          >{t("settings.uinput_variant")}
          <input type="text" maxlength="32" bind:value={draft.uinput_variant} />
          <span class="muted">{t("settings.uinput_detected", { layout: detected })}</span>
        </label>
      {/if}
      {#if snap.backend === "portal"}
        <button type="button" onclick={() => void api.resetPortalPermission()}>{t("settings.reset_wayland")}</button>
      {/if}
    {/if}
  </section>

  <div class="row">
    <button class="primary" type="submit">{t("phones.save")}</button>
    {#if saved}<span role="status">✓ {t("settings.saved")}</span>{/if}
  </div>
</form>
