<script lang="ts">
  import { untrack } from "svelte";
  import {
    PROFILE_KEYS,
    api,
    type Charset,
    type ControlPolicy,
    type PreviewStep,
    type Profile,
    type ProfileError,
    type Snapshot,
    type Token,
  } from "../lib/api";
  import { reason, t } from "../lib/i18n.svelte";
  import FieldList from "./FieldList.svelte";
  import TokenList from "./TokenList.svelte";

  let { snap }: { snap: Snapshot } = $props();

  const CONTROL_CHARS: [string, string][] = [
    ["U+001D", "GS"],
    ["U+001E", "RS"],
    ["U+001C", "FS"],
    ["U+001F", "US"],
    ["U+0004", "EOT"],
    ["U+0009", "HT (Tab)"],
    ["U+000A", "LF"],
    ["U+000D", "CR"],
  ];

  let draft = $state<Profile | null>(null);
  let original = $state("");
  let sample = $state("8412345678905");
  let steps = $state<PreviewStep[]>([]);
  let previewReason = $state<string | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let showExport = $state(false);
  let showImport = $state(false);
  let importText = $state("");
  let mapChar = $state("U+001D");
  let mapKind = $state<"text" | "key">("text");
  let mapValue = $state("|");
  // The profile waiting for the user to confirm its deletion, by ID. Asked in the page: not
  // every webview shows the native dialog.
  let deleting = $state<string | null>(null);

  const dirty = $derived(draft !== null && JSON.stringify($state.snapshot(draft)) !== original);
  const isNew = $derived(draft !== null && draft.id === "");
  const exported = $derived(JSON.stringify(snap.profiles, null, 2));
  const test = $derived(snap.profile_test);

  function blank(): Profile {
    return {
      id: "",
      name: "",
      before: [],
      after: [{ key: "Enter" }],
      fields: [],
      code: { control: "strip", charset: "unicode", max_len: 512, trim: true },
      char_delay_ms: 0,
      scan_delay_ms: 0,
    };
  }

  /** The draft as it is saved: what the form leaves blank is left out. */
  function clean(p: Profile): Profile {
    for (const f of p.fields) {
      f.label = f.label.trim();
      if (f.type === "choice") {
        f.options = (f.options ?? []).map((o) => o.trim()).filter((o) => o !== "");
        if (f.default !== undefined && !f.options.includes(f.default)) delete f.default;
      } else {
        delete f.options;
        if (f.type === "number") f.default = f.default?.trim();
      }
      if (!f.default) delete f.default;
    }
    return p;
  }

  const types = (id: string) => (tok: Token) => "field" in tok && tok.field === id;

  const fieldUsed = (id: string) =>
    draft !== null && (draft.before.some(types(id)) || draft.after.some(types(id)));

  /** Deletes a field and the tokens that type it. */
  function removeField(i: number): void {
    const f = draft?.fields[i];
    if (!draft || !f) return;
    draft.before = draft.before.filter((tok) => !types(f.id)(tok));
    draft.after = draft.after.filter((tok) => !types(f.id)(tok));
    draft.fields.splice(i, 1);
  }

  function load(p: Profile): void {
    deleting = null;
    draft = structuredClone($state.snapshot(p));
    original = JSON.stringify(draft);
  }

  function open(p: Profile): void {
    error = notice = null;
    load(p);
  }

  function create(): void {
    error = notice = null;
    draft = blank();
    original = "";
  }

  function duplicate(): void {
    if (!draft) return;
    const copy = structuredClone($state.snapshot(draft));
    copy.id = "";
    copy.name = t("profiles.copy_name", { name: copy.name });
    draft = copy;
    original = "";
  }

  function message(e: unknown): string {
    const err = e as Partial<ProfileError> | undefined;
    if (err && typeof err.code === "string") {
      if (err.code === "field" && typeof err.detail === "object") {
        const { problem, number } = err.detail;
        return `${t("profiles.error.invalid")}: ${t(`profiles.error.field.${problem}`, { n: number })}`;
      }
      const base = t(`profiles.error.${err.code}`);
      if (err.code === "cannot_test") return `${base} (${reason(String(err.detail))})`;
      return err.detail && err.code !== "default_undeletable" ? `${base}: ${err.detail}` : base;
    }
    return String(e);
  }

  async function save(): Promise<void> {
    if (!draft) return;
    error = notice = null;
    try {
      clean(draft);
      const id = await api.saveProfile($state.snapshot(draft));
      draft.id = id;
      original = JSON.stringify($state.snapshot(draft));
      notice = t("profiles.saved");
    } catch (e) {
      error = message(e);
    }
  }

  async function remove(): Promise<void> {
    if (!draft || draft.id === "" || draft.id === "default") return;
    deleting = null;
    error = notice = null;
    try {
      await api.deleteProfile(draft.id);
      draft = null;
    } catch (e) {
      error = message(e);
    }
  }

  async function runTest(): Promise<void> {
    if (!draft || draft.id === "") return;
    error = notice = null;
    try {
      await api.testProfile(draft.id, sample);
    } catch (e) {
      error = message(e);
    }
  }

  async function doImport(text: string): Promise<void> {
    error = notice = null;
    try {
      const n = await api.importProfiles(text);
      notice = t("profiles.imported", { n });
      importText = "";
      showImport = false;
    } catch (e) {
      error = message(e);
    }
  }

  async function onFile(ev: Event): Promise<void> {
    const file = (ev.currentTarget as HTMLInputElement).files?.[0];
    if (file) await doImport(await file.text());
  }

  async function copyExport(): Promise<void> {
    try {
      await navigator.clipboard.writeText(exported);
      notice = t("profiles.copied");
    } catch {
      // The text stays selectable in the box below.
    }
  }

  function addMap(): void {
    if (!draft) return;
    const map = { ...(draft.code.map ?? {}) };
    map[mapChar] = mapKind === "key" ? { key: mapValue } : { text: mapValue };
    draft.code.map = map;
  }

  function removeMap(k: string): void {
    if (!draft?.code.map) return;
    const map = { ...draft.code.map };
    delete map[k];
    draft.code.map = map;
  }

  function describe(v: { key: string } | { text: string }): string {
    return "key" in v ? `⌨ ${v.key}` : `“${v.text}”`;
  }

  // Keep the form in step with the PC while nothing is being edited.
  $effect(() => {
    void snap.profiles.rev;
    untrack(() => {
      if (!draft || draft.id === "" || dirty) return;
      const p = snap.profiles.items.find((x) => x.id === draft!.id);
      if (p) load(p);
      else draft = null;
    });
  });

  // Live preview: the same rendering a real scan gets, computed by the PC core.
  $effect(() => {
    if (!draft) return;
    const d = clean($state.snapshot(draft) as Profile);
    const s = sample;
    const timer = setTimeout(() => {
      api
        .previewProfile(d, s)
        .then((r) => {
          steps = r;
          previewReason = null;
        })
        .catch((e: unknown) => {
          steps = [];
          previewReason = String(e);
        });
    }, 150);
    return () => clearTimeout(timer);
  });

  const waitingSeconds = $derived(test ? Math.max(0, Math.ceil((test.due - Date.now()) / 1000)) : 0);
</script>

<h1 class="sr-only">{t("nav.profiles")}</h1>
<div class="layout">
  <aside class="card list" aria-label={t("profiles.list")}>
    <div class="row">
      <h2>{t("profiles.list")}</h2>
      <div class="spacer"></div>
      <button type="button" class="primary" onclick={create}>{t("profiles.new")}</button>
    </div>
    <ul>
      {#each snap.profiles.items as p (p.id)}
        <li>
          <button type="button" class:active={draft?.id === p.id} onclick={() => open(p)}>
            {p.name}
            {#if p.fields.length > 0}<span class="badge">{t("profiles.has_fields")}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
    <div class="row">
      <button type="button" onclick={() => ((showImport = !showImport), (showExport = false))}>{t("profiles.import")}</button>
      <button type="button" onclick={() => ((showExport = !showExport), (showImport = false))}>{t("profiles.export")}</button>
    </div>
  </aside>

  <section>
    {#if showImport}
      <div class="card">
        <h2>{t("profiles.import")}</h2>
        <p class="muted">{t("profiles.import_help")}</p>
        <input type="file" accept=".json,application/json" onchange={onFile} aria-label={t("profiles.import_file")} />
        <label class="field">
          {t("profiles.import_paste")}
          <textarea rows="5" class="mono" bind:value={importText}></textarea>
        </label>
        <button type="button" class="primary" disabled={!importText.trim()} onclick={() => void doImport(importText)}>
          {t("profiles.import")}
        </button>
      </div>
    {/if}
    {#if showExport}
      <div class="card">
        <h2>{t("profiles.export")}</h2>
        <p class="muted">{t("profiles.export_help")}</p>
        <textarea rows="8" class="mono" readonly value={exported} aria-label={t("profiles.export")}></textarea>
        <div class="row">
          <button type="button" onclick={() => void copyExport()}>{t("profiles.copy")}</button>
          <a
            href={"data:application/json;charset=utf-8," + encodeURIComponent(exported)}
            download="beepbridge-profiles.json">{t("profiles.download")}</a
          >
        </div>
      </div>
    {/if}
    {#if error}<p class="card error" role="alert">⛔ {error}</p>{/if}
    {#if notice}<p class="card" role="status">✓ {notice}</p>{/if}

    {#if !draft}
      <p class="muted">{t("profiles.pick")}</p>
    {:else}
      <form
        class="card"
        onsubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <label class="field">
          {t("profiles.name")}
          <input bind:value={draft.name} maxlength="64" required />
        </label>
        {#key draft.id}
          <FieldList bind:fields={draft.fields} used={fieldUsed} onremove={removeField} />
        {/key}
        <TokenList bind:tokens={draft.before} fields={draft.fields} label={t("profiles.before")} />
        <div class="code-row"><span class="badge mono">{t("profiles.code_here")}</span></div>
        <TokenList bind:tokens={draft.after} fields={draft.fields} label={t("profiles.after")} />

        <fieldset class="rules">
          <legend>{t("profiles.rules")}</legend>
          <div class="grid">
            <label class="field">
              {t("profiles.control")}
              <select bind:value={draft.code.control}>
                {#each ["strip", "space", "map"] as c (c)}
                  <option value={c as ControlPolicy}>{t(`profiles.control.${c}`)}</option>
                {/each}
              </select>
            </label>
            <label class="field">
              {t("profiles.charset")}
              <select bind:value={draft.code.charset}>
                {#each ["unicode", "ascii-printable", "alnum", "digits"] as c (c)}
                  <option value={c as Charset}>{t(`profiles.charset.${c}`)}</option>
                {/each}
              </select>
            </label>
            <label class="field">
              {t("profiles.max_len")}
              <input type="number" min="1" max="4096" bind:value={draft.code.max_len} />
            </label>
            <label class="check">
              <input type="checkbox" bind:checked={draft.code.trim} />
              {t("profiles.trim")}
            </label>
            <label class="field">
              {t("profiles.char_delay")}
              <input type="number" min="0" max="10000" bind:value={draft.char_delay_ms} />
            </label>
            <label class="field">
              {t("profiles.scan_delay")}
              <input type="number" min="0" max="10000" bind:value={draft.scan_delay_ms} />
            </label>
          </div>
          {#if draft.code.control === "map"}
            <p class="muted">{t("profiles.map_help")}</p>
            <ul class="maps">
              {#each Object.entries(draft.code.map ?? {}) as [k, v] (k)}
                <li>
                  <span class="mono">{k}</span> → {describe(v)}
                  <button type="button" class="danger" onclick={() => removeMap(k)} aria-label={t("profiles.remove")}>✕</button>
                </li>
              {/each}
            </ul>
            <div class="row">
              <select bind:value={mapChar} aria-label={t("profiles.map_char")}>
                {#each CONTROL_CHARS as [cp, name] (cp)}
                  <option value={cp}>{cp} {name}</option>
                {/each}
              </select>
              <select bind:value={mapKind} aria-label={t("profiles.map_kind")}>
                <option value="text">{t("profiles.token.text")}</option>
                <option value="key">{t("profiles.token.key")}</option>
              </select>
              {#if mapKind === "key"}
                <select bind:value={mapValue}>
                  {#each PROFILE_KEYS as k (k)}<option value={k}>{k}</option>{/each}
                </select>
              {:else}
                <input bind:value={mapValue} maxlength="64" class="mono" />
              {/if}
              <button type="button" onclick={addMap}>{t("profiles.map_add")}</button>
            </div>
          {/if}
        </fieldset>

        <div class="preview" aria-live="polite">
          <h2>{t("profiles.preview")}</h2>
          <label class="field">
            {t("profiles.sample")}
            <input class="mono" bind:value={sample} maxlength="200" />
          </label>
          {#if draft.fields.length > 0}<p class="muted">{t("profiles.preview_fields")}</p>{/if}
          {#if previewReason}
            <p class="error-text">⛔ {reason(previewReason)}</p>
          {:else}
            <p class="steps">
              {#each steps as s, i (i)}
                {#if s.kind === "text"}
                  <span class="step text mono">{s.value}</span>
                {:else if s.kind === "key"}
                  <span class="step key">⌨ {s.value}</span>
                {:else}
                  <span class="step delay">⏱ {s.value} ms</span>
                {/if}
              {/each}
            </p>
          {/if}
        </div>

        <div class="row">
          <button class="primary" type="submit" disabled={!dirty}>{t("phones.save")}</button>
          <button type="button" onclick={runTest} disabled={isNew || dirty || (test?.state === "waiting")}>
            {t("profiles.test")}
          </button>
          <button type="button" onclick={duplicate}>{t("profiles.duplicate")}</button>
          <div class="spacer"></div>
          {#if !isNew && draft.id !== "default"}
            <button type="button" class="danger" onclick={() => (deleting = draft?.id ?? null)}>
              {t("profiles.delete")}
            </button>
          {/if}
        </div>
        {#if deleting !== null && deleting === draft.id}
          <div class="confirm" role="alert">
            <span class="text">
              <span aria-hidden="true">⚠</span>
              {t("profiles.delete_confirm", { name: draft.name })}
            </span>
            <button type="button" class="danger" onclick={() => void remove()}>{t("profiles.delete")}</button>
            <button type="button" onclick={() => (deleting = null)}>{t("phones.cancel")}</button>
          </div>
        {/if}
        {#if dirty && !isNew}<p class="muted">{t("profiles.test_needs_save")}</p>{/if}
        {#if test}
          <p class="card attention" role="status">
            {#if test.state === "waiting"}
              ⏳ {t("profiles.test_waiting", { n: waitingSeconds })}
            {:else if test.state === "typing"}
              ⌨ {t("profiles.test_typing")}
            {:else if test.state === "typed"}
              ✓ {t("profiles.test_typed")}
            {:else if test.state === "refused"}
              ⛔ {t("profiles.test_refused", { reason: reason(test.reason) })}
            {:else}
              ⛔ {t("profiles.test_failed")}
            {/if}
          </p>
        {/if}
      </form>
    {/if}
  </section>
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: 220px 1fr;
    gap: 1rem;
    align-items: start;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }

  .list ul {
    list-style: none;
    padding: 0;
    margin: 0.5rem 0;
    display: grid;
    gap: 0.25rem;
  }

  .list li button {
    width: 100%;
    text-align: left;
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
  }

  .list li button.active {
    background: var(--surface-2);
    font-weight: 600;
    box-shadow: inset 3px 0 0 var(--accent);
  }

  .code-row {
    margin: 0 0 0.75rem;
  }

  fieldset.rules {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    margin: 0 0 0.75rem;
    padding: 0.5rem 0.75rem;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
    gap: 0 1rem;
  }

  /* A long option must not widen its column: the label wraps and the control shrinks. */
  .grid .field {
    grid-template-columns: minmax(0, 1fr);
    align-content: start;
  }

  .grid select,
  .grid input:not([type="checkbox"]) {
    width: 100%;
  }

  .maps {
    list-style: none;
    padding: 0;
    margin: 0 0 0.5rem;
  }

  .preview {
    background: var(--surface-2);
    border-radius: var(--radius);
    padding: 0.75rem;
    margin-bottom: 0.75rem;
  }

  .steps {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    margin: 0;
  }

  .step {
    padding: 0.15rem 0.5rem;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface);
  }

  .step.key {
    font-weight: 600;
  }

  .step.delay {
    color: var(--muted);
  }

  .error-text {
    color: var(--error);
    margin: 0;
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
