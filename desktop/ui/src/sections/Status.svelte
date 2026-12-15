<script lang="ts">
  import { api, type Snapshot } from "../lib/api";
  import { clock, reason, t } from "../lib/i18n.svelte";

  let { snap }: { snap: Snapshot } = $props();
  let revealed = $state<Record<string, boolean>>({});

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
</script>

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
    <table>
      <tbody>
        {#each snap.uncertain as s (key(s))}
          <tr>
            <td>{s.phone}</td>
            <td class="mono">#{s.seq}</td>
            <td>{reason(s.reason)}</td>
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
              {t(`scan.${s.status}`)}
              {#if s.reason}<span class="muted">({reason(s.reason)})</span>{/if}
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
  <h2>{t("status.this_pc")}: {snap.name}</h2>
  <div class="muted">{t("status.fingerprint")}: <span class="mono">{snap.fingerprint}</span></div>
  <div class="muted">{t("status.listening", { addresses: snap.addresses.join(", ") || "—", port: snap.port })}</div>
</section>
