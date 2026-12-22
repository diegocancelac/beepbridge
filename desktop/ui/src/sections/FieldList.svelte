<script lang="ts">
  import { MAX_FIELDS, type FieldDef, type FieldType } from "../lib/api";
  import { t } from "../lib/i18n.svelte";

  let {
    fields = $bindable(),
    used,
    onremove,
  }: {
    fields: FieldDef[];
    /** Whether a token types the field. */
    used: (id: string) => boolean;
    onremove: (index: number) => void;
  } = $props();

  // The field waiting for the user to confirm its deletion. Asked in the page: not every
  // webview shows the native dialog.
  let asking = $state<string | null>(null);

  function ask(i: number, id: string): void {
    if (used(id) && asking !== id) asking = id;
    else remove(i);
  }

  function remove(i: number): void {
    asking = null;
    onremove(i);
  }

  /** A new random ID: a field added again is never the one a waiting scan was taken for. */
  function newId(): string {
    const bytes = crypto.getRandomValues(new Uint8Array(6));
    return "f" + Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  }

  function add(): void {
    if (fields.length >= MAX_FIELDS) return;
    fields.push({ id: newId(), label: "", type: "text", mode: "each", required: false });
  }

  function move(i: number, d: -1 | 1): void {
    const a = fields[i];
    const b = fields[i + d];
    if (a === undefined || b === undefined) return;
    fields[i] = b;
    fields[i + d] = a;
  }

  function setType(f: FieldDef, type: FieldType): void {
    f.type = type;
    delete f.default;
    if (type === "choice") f.options ??= [];
    else delete f.options;
  }

  const options = (f: FieldDef) => (f.options ?? []).map((o) => o.trim()).filter((o) => o !== "");
</script>

<fieldset class="fields">
  <legend>{t("profiles.fields")}</legend>
  <p class="muted">{t("profiles.fields_help")}</p>
  <ol>
    {#each fields as f, i (f.id)}
      <li>
        <div class="row">
          <label class="field grow">
            {t("profiles.field_label")}
            <input bind:value={f.label} maxlength="64" required />
          </label>
          <label class="field">
            {t("profiles.field_type")}
            <select value={f.type} onchange={(e) => setType(f, e.currentTarget.value as FieldType)}>
              {#each ["text", "number", "choice"] as k (k)}
                <option value={k}>{t(`profiles.field_type.${k}`)}</option>
              {/each}
            </select>
          </label>
          <label class="field">
            {t("profiles.field_mode")}
            <select bind:value={f.mode}>
              <option value="each">{t("profiles.field_mode.each")}</option>
              <option value="batch">{t("profiles.field_mode.batch")}</option>
            </select>
          </label>
          <label class="check">
            <input type="checkbox" checked={f.required ?? false} onchange={(e) => (f.required = e.currentTarget.checked)} />
            {t("profiles.field_required")}
          </label>
        </div>
        <div class="row">
          {#if f.type === "choice"}
            <label class="field grow">
              {t("profiles.field_options")}
              <textarea
                rows="3"
                value={(f.options ?? []).join("\n")}
                oninput={(e) => (f.options = e.currentTarget.value.split("\n"))}></textarea>
            </label>
            <label class="field grow">
              {t("profiles.field_default")}
              <select
                value={f.default ?? ""}
                onchange={(e) => (f.default = e.currentTarget.value || undefined)}
              >
                <option value="">{t("profiles.field_no_default")}</option>
                {#each options(f) as o, j (j)}
                  <option value={o}>{o}</option>
                {/each}
              </select>
            </label>
          {:else}
            <label class="field grow">
              {t("profiles.field_default")}
              <input
                value={f.default ?? ""}
                inputmode={f.type === "number" ? "decimal" : "text"}
                maxlength="256"
                oninput={(e) => (f.default = e.currentTarget.value || undefined)}
              />
            </label>
          {/if}
          <span class="ctl">
            <button type="button" onclick={() => move(i, -1)} disabled={i === 0} aria-label={t("profiles.up")}>↑</button>
            <button type="button" onclick={() => move(i, 1)} disabled={i === fields.length - 1} aria-label={t("profiles.down")}>↓</button>
            <button type="button" class="danger" onclick={() => ask(i, f.id)} aria-label={t("profiles.remove")}>✕</button>
          </span>
        </div>
        {#if asking === f.id}
          <div class="row warning" role="alert">
            <span class="grow">
              <span aria-hidden="true">⚠</span>
              {t("profiles.field_delete_used", { name: f.label || t("profiles.field_unnamed", { n: i + 1 }) })}
            </span>
            <button type="button" class="danger" onclick={() => remove(i)}>{t("profiles.field_delete")}</button>
            <button type="button" onclick={() => (asking = null)}>{t("profiles.field_keep")}</button>
          </div>
        {/if}
      </li>
    {/each}
  </ol>
  <button type="button" onclick={add} disabled={fields.length >= MAX_FIELDS}>+ {t("profiles.token.field")}</button>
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

  p {
    margin: 0 0 0.5rem;
  }

  ol {
    list-style: none;
    margin: 0 0 0.5rem;
    padding: 0;
    display: grid;
    gap: 0.75rem;
  }

  li {
    border-bottom: 1px solid var(--border);
  }

  li .row {
    align-items: flex-end;
  }

  li label {
    margin-bottom: 0.5rem;
  }

  .grow {
    flex: 1 1 10rem;
    min-width: 0;
  }

  .grow input,
  .grow select {
    width: 100%;
    min-width: 0;
  }

  .warning {
    align-items: center;
    border-left: 4px solid var(--amber);
    padding: 0.25rem 0.5rem;
    margin-bottom: 0.5rem;
  }

  .ctl {
    display: inline-flex;
    gap: 0.25rem;
    margin-bottom: 0.5rem;
  }

  .ctl button {
    padding: 0.15rem 0.5rem;
  }

  textarea {
    width: 100%;
    font: inherit;
    color: var(--text);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.4rem 0.5rem;
  }
</style>
