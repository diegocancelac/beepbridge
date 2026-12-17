<script lang="ts">
  import { api, type AppInfo } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import LicenseGroup from "./LicenseGroup.svelte";

  let { info }: { info: AppInfo } = $props();

  interface Group {
    packages: string[];
    text: string;
  }
  interface Licenses {
    rust: Group[];
    frontend: Group[];
  }

  let licenses = $state<Licenses | null>(null);
  let failed = $state(false);
  let open = $state(false);

  // The licence data is a separate chunk, loaded the first time the list is opened.
  async function toggle(): Promise<void> {
    open = !open;
    if (open && !licenses) {
      failed = false;
      try {
        licenses = (await import("../generated/third-party.json")).default as Licenses;
      } catch {
        failed = true;
      }
    }
  }

  // The window never navigates: the system browser opens the page.
  function go(e: MouseEvent, target: "site" | "repo"): void {
    e.preventDefault();
    void api.openLink(target);
  }
</script>

<section class="card about">
  <h2>{t("app.name")}</h2>
  <p class="muted">{t("about.version", { version: info.version })} · {t("about.license")}</p>
  <p>
    {t("about.created_by")}
    <a href={info.site} onclick={(e) => go(e, "site")}>diegocancela.cc</a>
  </p>
  <p><a href={info.repo} onclick={(e) => go(e, "repo")}>{t("about.source")}</a></p>
</section>

<section class="secondary">
  <button class="link" aria-expanded={open} onclick={() => void toggle()}>
    {open ? "▾" : "▸"} {t("about.third_party")}
  </button>
  {#if open}
    <p class="muted help">{t("about.third_party_help")}</p>
    {#if failed}
      <p role="alert">{t("about.load_failed")}</p>
    {:else if !licenses}
      <p class="muted" role="status">{t("about.loading")}</p>
    {:else}
      <h3>{t("about.third_party_rust")}</h3>
      {#each licenses.rust as g, i (i)}
        <LicenseGroup packages={g.packages} text={g.text} />
      {/each}
      <h3>{t("about.third_party_frontend")}</h3>
      {#each licenses.frontend as g, i (i)}
        <LicenseGroup packages={g.packages} text={g.text} />
      {/each}
    {/if}
  {/if}
</section>

<style>
  .about p {
    margin: 0.25rem 0;
  }

  a {
    color: var(--accent);
  }

  .secondary {
    margin-top: 1.5rem;
  }

  .secondary h3 {
    margin-top: 1rem;
    font-size: 0.95rem;
  }

  button.link {
    border: none;
    background: transparent;
    padding: 0.2rem 0;
    color: var(--muted);
    font-size: 0.9rem;
  }

  button.link:hover {
    background: transparent;
    color: var(--text);
  }

  .help {
    font-size: 0.85rem;
  }
</style>
