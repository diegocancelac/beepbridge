<script lang="ts">
  import { onMount } from "svelte";
  import { api, type AppInfo, type Snapshot } from "./lib/api";
  import { setLanguage, t } from "./lib/i18n.svelte";
  import { applyTheme } from "./lib/theme";
  import Checks from "./sections/Checks.svelte";
  import Phones from "./sections/Phones.svelte";
  import Profiles from "./sections/Profiles.svelte";
  import About from "./sections/About.svelte";
  import Settings from "./sections/Settings.svelte";
  import Status from "./sections/Status.svelte";

  type Section = "status" | "phones" | "profiles" | "settings" | "about";

  let snap = $state<Snapshot | null>(null);
  let info = $state<AppInfo>({ version: "", tray_available: true, site: "", repo: "" });
  let section = $state<Section>("status");

  async function refresh(): Promise<void> {
    snap = await api.snapshot();
    setLanguage(snap.settings.language);
    applyTheme(snap.settings.theme);
  }

  onMount(() => {
    setLanguage("system");
    void refresh();
    void api.appInfo().then((i) => (info = i));
    const unlisten = api.onChanged(() => void refresh());
    const unlistenNav = api.onNavigate((s) => {
      if (s === "status" || s === "phones" || s === "profiles" || s === "settings" || s === "about")
        section = s;
    });
    // The pairing countdown and "last seen" need a periodic redraw.
    const timer = setInterval(() => {
      if (snap) snap = { ...snap };
    }, 1000);
    const hash = window.location.hash.slice(1);
    if (hash === "phones" || hash === "profiles" || hash === "settings" || hash === "about")
      section = hash;
    return () => {
      clearInterval(timer);
      void unlisten.then((f) => f());
      void unlistenNav.then((f) => f());
    };
  });

  const tabs: Section[] = ["status", "phones", "profiles", "settings"];
</script>

<div class="shell">
  <nav aria-label="BeepBridge">
    <div class="brand">{t("app.name")}</div>
    {#each tabs as tab (tab)}
      <button
        class:active={section === tab}
        aria-current={section === tab ? "page" : undefined}
        onclick={() => (section = tab)}
      >
        {t(`nav.${tab}`)}
      </button>
    {/each}
    <button
      class="about-link"
      class:active={section === "about"}
      aria-current={section === "about" ? "page" : undefined}
      onclick={() => (section = "about")}
    >
      {t("nav.about")}
    </button>
  </nav>
  <main>
    {#if snap}
      <Checks {snap} {info} />
      {#if section === "status"}
        <Status {snap} />
      {:else if section === "phones"}
        <Phones {snap} />
      {:else if section === "profiles"}
        <Profiles {snap} />
      {:else if section === "settings"}
        <Settings {snap} />
      {:else}
        <About {info} />
      {/if}
    {/if}
  </main>
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 180px 1fr;
    min-height: 100vh;
  }

  nav {
    background: var(--surface);
    border-right: 1px solid var(--border);
    padding: 1rem 0.75rem;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .brand {
    font-weight: 700;
    font-size: 1.1rem;
    color: var(--accent);
    margin: 0 0.5rem 1rem;
  }

  nav button {
    text-align: left;
    border: none;
    background: transparent;
  }

  nav button.active {
    background: var(--surface-2);
    font-weight: 600;
    box-shadow: inset 3px 0 0 var(--accent);
  }

  /* A discreet entry at the bottom of the navigation. */
  nav .about-link {
    margin-top: auto;
    font-size: 0.85rem;
    color: var(--muted);
  }

  nav .about-link.active {
    color: var(--text);
  }

  main {
    padding: 1.25rem 1.5rem;
    max-width: 1000px;
  }
</style>
