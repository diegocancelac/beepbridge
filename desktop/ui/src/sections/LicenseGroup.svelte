<script lang="ts">
  import { t } from "../lib/i18n.svelte";

  let { packages, text }: { packages: string[]; text: string } = $props();

  // The licence text is only put in the page when the entry is opened: the lists have
  // hundreds of entries and most are never read.
  let shown = $state(false);

  const summary = $derived(
    packages.length <= 3
      ? packages.join(", ")
      : t("about.and_more", { names: packages.slice(0, 3).join(", "), n: packages.length - 3 }),
  );
</script>

<details ontoggle={(e) => (shown = e.currentTarget.open)}>
  <summary>{summary}</summary>
  {#if shown}
    {#if packages.length > 3}<p class="muted">{packages.join(", ")}</p>{/if}
    <pre class="mono">{text}</pre>
  {/if}
</details>

<style>
  details {
    border-bottom: 1px solid var(--border);
    padding: 0.35rem 0;
  }

  summary {
    cursor: pointer;
    overflow-wrap: anywhere;
  }

  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 0.8rem;
    margin: 0.5rem 0;
  }

  p {
    margin: 0.5rem 0 0;
    font-size: 0.85rem;
    overflow-wrap: anywhere;
  }
</style>
