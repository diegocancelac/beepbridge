<script lang="ts">
  import { api, type Snapshot } from "../lib/api";
  import { clock, reason, t } from "../lib/i18n.svelte";

  let { snap }: { snap: Snapshot } = $props();
  let revealed = $state<Record<string, boolean>>({});
  let now = $state(Date.now());

  // The countdown is drawn from the end time, so it needs a clock only while one runs.
  $effect(() => {
    if (snap.releases.length === 0) return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 250);
    return () => clearInterval(timer);
  });

  const seconds = (due: number) => Math.max(0, Math.ceil((due - now) / 1000));

  let openFailed = $state(false);
  async function openFolder(): Promise<void> {
    openFailed = false;
    await api.openScanLogFolder().catch(() => (openFailed = true));
  }

  const connected = $derived(snap.phones.filter((p) => p.connected));
  const icon: Record<string, string> = { armed: "●", paused: "❚❚", unavailable: "✕" };
  const statusIcon: Record<string, string> = {
    typed: "✓",
    failed: "✕",
    rejected: "✕",
    uncertain: "?",
    deferred: "↩",
    cancelled: "–",
    received: "…",
    typing: "…",
    unknown: "?",
  };
  const key = (s: { device_id: string; seq: number }) => `${s.device_id}:${s.seq}`;
  // Typing stopped part way through: some of the scan is in the window it went to.
  const partial = (s: { status: string; reason: string | null }) =>
    s.status === "uncertain" && s.reason === "focus_changed";
  // A change of window or a locked screen cuts a scan off: the reason on the wire is one.
  const why = (s: { status: string; reason: string | null }) =>
    partial(s) ? t("reason.typing_cut") : reason(s.reason);
</script>

{#each snap.releases as r (r.due + r.phone)}
  <section class="card attention" role="alert" aria-live="assertive">
    <div class="row">
      <div>
        <h2>
          <span aria-hidden="true">⏳</span>
          {t("release.banner", { n: r.count, phone: r.phone, s: seconds(r.due) })}
        </h2>
        <div class="target">{r.target ?? t("release.focused_window")}</div>
        <div class="muted">{r.target ? t("release.focus_help") : t("release.no_watch")}</div>
      </div>
      <div class="spacer"></div>
      <button class="primary" onclick={() => void api.cancelReleases()}>{t("release.cancel")}</button>
    </div>
  </section>
{/each}

<section class="card" class:attention={snap.typing !== "armed"}>
  <div class="row">
    <div>
      <h2>
        <span aria-hidden="true">{icon[snap.typing]}</span>
        {t(`typing.${snap.typing}`)}
      </h2>
      {#if snap.reason}<div class="muted">{reason(snap.reason)}</div>{/if}
      <div class="muted">
        {t("status.queue", { n: snap.queue })} · {t("status.backend", { backend: t(`backend.${snap.backend}`) })}
      </div>
    </div>
    <div class="spacer"></div>
    {#if snap.typing === "paused"}
      <button class="primary" onclick={() => void api.setPaused(false)}>{t("typing.resume")}</button>
    {:else}
      <button onclick={() => void api.setPaused(true)} disabled={snap.typing === "unavailable"}>
        {t("typing.pause")}
      </button>
    {/if}
  </div>
</section>

<section class="card">
  <h2>{t("status.phones")}</h2>
  {#if connected.length === 0}
    <p class="muted">{t("status.no_phones")}</p>
  {:else}
    <ul>
      {#each connected as p (p.id)}
        <li>{p.name} <span class="muted mono">{p.fingerprint}</span></li>
      {/each}
    </ul>
  {/if}
</section>

{#if snap.uncertain.length > 0}
  <section class="card attention">
    <h2>⚠ {t("status.uncertain")}</h2>
    <p class="muted">{t("status.uncertain_help")}</p>
    {#if snap.uncertain.some(partial)}
      <p><strong>{t("status.partial_help")}</strong></p>
    {/if}
    <table>
      <tbody>
        {#each snap.uncertain as s (key(s))}
          <tr>
            <td>{s.phone}</td>
            <td class="mono">#{s.seq}</td>
            <td>{partial(s) ? `${t("scan.partial")}: ${why(s)}` : why(s)}</td>
            <td class="muted">{clock(s.at)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </section>
{/if}

<section class="card">
  <h2>{t("status.recent")}</h2>
  {#if snap.recent.length === 0}
    <p class="muted">{t("status.no_recent")}</p>
  {:else}
    <table>
      <tbody>
        {#each snap.recent as s (key(s))}
          <tr>
            <td class="muted">{clock(s.at)}</td>
            <td>{s.phone}</td>
            <td>
              <span aria-hidden="true">{statusIcon[s.status]}</span>
              {t(partial(s) ? "scan.partial" : `scan.${s.status}`)}
              {#if s.reason}<span class="muted">({why(s)})</span>{/if}
            </td>
            <td class="mono">
              {#if s.code}
                {#if revealed[key(s)]}
                  {s.code}
                  <button onclick={() => (revealed[key(s)] = false)} aria-label={t("status.hide")}>🙈</button>
                {:else}
                  •••••• <button onclick={() => (revealed[key(s)] = true)}>{t("status.reveal")}</button>
                {/if}
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</section>

<section class="card">
  <h2>{t("log.title")}</h2>
  {#if !snap.scan_log.enabled}
    <p class="muted">{t("log.state_off")}</p>
  {:else}
    <p>
      <span aria-hidden="true">{snap.scan_log.error ? "✕" : "✓"}</span>
      {snap.scan_log.error ? t("log.banner_title") : t("log.state_on")}
    </p>
    {#if snap.scan_log.pending > 0}
      <p class="muted">{t("log.state_pending", { n: snap.scan_log.pending })}</p>
    {/if}
  {/if}
  <p class="muted mono path">{snap.scan_log.folder}</p>
  <button onclick={() => void openFolder()}>{t("log.open_status")}</button>
  {#if openFailed}<p role="alert">✕ {t("log.open_failed")}</p>{/if}
</section>

<section class="card">
  <h2>{t("status.this_pc")}: {snap.name}</h2>
  <div class="muted">{t("status.fingerprint")}: <span class="mono">{snap.fingerprint}</span></div>
  <div class="muted">{t("status.listening", { addresses: snap.addresses.join(", ") || "—", port: snap.port })}</div>
</section>

<style>
  .path {
    word-break: break-all;
  }

  .target {
    font-weight: 600;
    word-break: break-word;
  }
</style>
