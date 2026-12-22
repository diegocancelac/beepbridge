<script lang="ts">
  import { PROFILE_KEYS, type FieldDef, type Modifier, type Token } from "../lib/api";
  import { t } from "../lib/i18n.svelte";

  let {
    tokens = $bindable(),
    label,
    fields,
  }: { tokens: Token[]; label: string; fields: FieldDef[] } = $props();

  const MODS: Modifier[] = ["ctrl", "alt", "shift", "meta"];
  const MAX_TOKENS = 64;

  function add(kind: "text" | "key" | "delay" | "field"): void {
    if (tokens.length >= MAX_TOKENS) return;
    const first = fields[0];
    if (kind === "field") {
      if (first) tokens.push({ field: first.id });
    } else if (kind === "text") tokens.push({ text: "" });
    else if (kind === "key") tokens.push({ key: "Enter" });
    else tokens.push({ delay_ms: 200 });
  }

  function move(i: number, d: -1 | 1): void {
    const j = i + d;
    if (j < 0 || j >= tokens.length) return;
    const a = tokens[i];
    const b = tokens[j];
    if (a === undefined || b === undefined) return;
    tokens[i] = b;
    tokens[j] = a;
  }

  function toggleMod(tok: { key: string; mods?: Modifier[] }, m: Modifier): void {
    const cur = tok.mods ?? [];
    tok.mods = cur.includes(m) ? cur.filter((x) => x !== m) : [...cur, m];
  }
</script>

<fieldset class="tokens">
  <legend>{label}</legend>
  {#if tokens.length === 0}
    <p class="muted">{t("profiles.tokens_empty")}</p>
  {/if}
  <ol>
    {#each tokens as tok, i (i)}
      <li>
        {#if "text" in tok}
          <span class="kind">{t("profiles.token.text")}</span>
          <input
            class="grow mono"
            bind:value={tok.text}
            maxlength="256"
            aria-label={t("profiles.token.text")}
          />
        {:else if "key" in tok}
          <span class="kind">{t("profiles.token.key")}</span>
          <select bind:value={tok.key} aria-label={t("profiles.token.key")}>
            {#each PROFILE_KEYS as k (k)}
              <option value={k}>{k}</option>
            {/each}
          </select>
          {#each MODS as m (m)}
            <label class="mod">
              <input type="checkbox" checked={tok.mods?.includes(m) ?? false} onchange={() => toggleMod(tok, m)} />
              {m}
            </label>
          {/each}
        {:else if "delay_ms" in tok}
          <span class="kind">{t("profiles.token.delay")}</span>
          <input
            type="number"
            min="0"
            max="10000"
            bind:value={tok.delay_ms}
            aria-label={t("profiles.token.delay")}
          />
          <span class="muted">ms</span>
        {:else}
          <span class="kind">{t("profiles.token.field")}</span>
          <select bind:value={tok.field} aria-label={t("profiles.token.field")}>
            {#each fields as f, j (f.id)}
              <option value={f.id}>{f.label || t("profiles.field_unnamed", { n: j + 1 })}</option>
            {/each}
          </select>
        {/if}
        <span class="ctl">
          <button type="button" onclick={() => move(i, -1)} disabled={i === 0} aria-label={t("profiles.up")}>↑</button>
          <button type="button" onclick={() => move(i, 1)} disabled={i === tokens.length - 1} aria-label={t("profiles.down")}>↓</button>
          <button type="button" class="danger" onclick={() => tokens.splice(i, 1)} aria-label={t("profiles.remove")}>✕</button>
        </span>
      </li>
    {/each}
  </ol>
  <div class="row">
    <button type="button" onclick={() => add("text")}>+ {t("profiles.token.text")}</button>
    <button type="button" onclick={() => add("key")}>+ {t("profiles.token.key")}</button>
    <button type="button" onclick={() => add("delay")}>+ {t("profiles.token.delay")}</button>
    <button type="button" onclick={() => add("field")} disabled={fields.length === 0}>+ {t("profiles.token.field")}</button>
  </div>
</fieldset>

<style>
  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    margin: 0 0 0.75rem;
    padding: 0.5rem 0.75rem 0.75rem;
  }

  legend {
    font-weight: 600;
    padding: 0 0.3rem;
  }

  ol {
    list-style: none;
    margin: 0 0 0.5rem;
    padding: 0;
    display: grid;
    gap: 0.4rem;
  }

  li {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .kind {
    min-width: 4.5rem;
    color: var(--muted);
    font-size: 0.85rem;
  }

  .grow {
    flex: 1;
    min-width: 8rem;
  }

  .mod {
    display: inline-flex;
    gap: 0.2rem;
    align-items: center;
    font-size: 0.85rem;
  }

  .ctl {
    margin-left: auto;
    display: inline-flex;
    gap: 0.25rem;
  }

  .ctl button {
    padding: 0.15rem 0.5rem;
  }
</style>
