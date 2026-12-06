<script lang="ts">
  // Settings, as a sheet over the notes: appearance, protection, export and import, about.
  import { app, describe } from "../lib/app.svelte";
  import { api, toCmdError } from "../lib/api";
  import { copyText, importPaths, openLink, savePath } from "../lib/dialogs";
  import { keyLines, keychainName } from "../lib/format";
  import type { Settings } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";

  const MIN_PASSPHRASE = 8;
  const REPO = "https://github.com/Capy-s-AI-Projects/Burreau";

  const mode = $derived(app.status?.vault === "passphrase" ? "passphrase" : "keychain");

  /** Which protection form is open, if any. */
  let form = $state<null | "passphrase" | "keychain" | "recovery">(null);
  let current = $state("");
  let next = $state("");
  let again = $state("");
  let shownKey = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let copied = $state(false);

  const nextProblem = $derived(
    next.length < MIN_PASSPHRASE
      ? `At least ${MIN_PASSPHRASE} characters.`
      : next !== again
        ? "The two passphrases don't match."
        : null,
  );

  const themes: { value: Settings["theme"]; label: string }[] = [
    { value: "system", label: "Match the system" },
    { value: "light", label: "Light" },
    { value: "dark", label: "Dark" },
  ];

  function close() {
    app.settingsOpen = false;
    shownKey = null;
  }

  function openForm(f: typeof form) {
    form = form === f ? null : f;
    current = "";
    next = "";
    again = "";
    error = null;
    shownKey = null;
  }

  async function attempt(f: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await f();
    } catch (e) {
      error = describe(toCmdError(e));
    } finally {
      busy = false;
    }
  }

  const usePassphrase = () =>
    attempt(async () => {
      if (nextProblem) return;
      await api.setProtection(next, mode === "passphrase" ? current : null);
      app.status = await api.appStatus();
      app.showToast({ text: mode === "passphrase" ? "Passphrase changed." : "Burreau will ask for your passphrase from now on." });
      openForm(null);
    });

  const useKeychain = () =>
    attempt(async () => {
      await api.setProtection(null, current);
      app.status = await api.appStatus();
      app.showToast({ text: `The key is in ${keychainName} now. No more passphrase.` });
      openForm(null);
    });

  const showRecovery = () =>
    attempt(async () => {
      shownKey = await api.recoveryKey(mode === "passphrase" ? current : null);
      current = "";
    });

  async function exportAll() {
    await app.flush();
    const day = new Date().toISOString().slice(0, 10);
    const path = await savePath(`Burreau export ${day}.zip`, "zip", "Zip archive");
    if (!path) return;
    try {
      const n = await api.exportAll(path);
      app.showToast({ text: `Exported ${n} ${n === 1 ? "note" : "notes"}.` });
    } catch (e) {
      app.showError(e);
    }
  }

  async function importNotes(folder: boolean) {
    const paths = await importPaths(folder);
    if (paths.length === 0) return;
    try {
      const r = await api.importPaths(paths);
      const skipped = r.skipped.length ? ` Skipped ${r.skipped.length}: ${r.skipped.slice(0, 2).map(([p, why]) => `${p.split(/[\\/]/).pop()} (${why})`).join(", ")}${r.skipped.length > 2 ? "…" : ""}` : "";
      app.showToast({ text: `Imported ${r.imported} ${r.imported === 1 ? "note" : "notes"}.${skipped}` }, 9000);
      await Promise.all([app.refresh(), app.refreshTags()]);
    } catch (e) {
      app.showError(e);
    }
  }

  async function lockNow() {
    close();
    await app.lock();
  }

  async function copyKey() {
    if (shownKey) copied = await copyText(shownKey);
    if (copied) setTimeout(() => (copied = false), 2000);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && close()}>
  <div class="sheet" role="dialog" aria-modal="true" aria-labelledby="settings-title">
    <header>
      <h2 id="settings-title">Settings</h2>
      <button class="icon-btn" aria-label="Close" title="Close (Esc)" onclick={close}><Icon name="close" /></button>
    </header>

    <section>
      <h3>Appearance</h3>
      <div class="row">
        <span class="label">Theme</span>
        <div class="segmented" role="radiogroup" aria-label="Theme">
          {#each themes as t (t.value)}
            <button
              role="radio"
              aria-checked={app.settings.theme === t.value}
              class:on={app.settings.theme === t.value}
              onclick={() => app.saveSettings({ theme: t.value })}>{t.label}</button
            >
          {/each}
        </div>
      </div>
      <div class="row">
        <label class="label" for="font-size">Note text size</label>
        <input
          id="font-size"
          type="range"
          min="12"
          max="28"
          step="1"
          value={app.settings.fontSize}
          oninput={(e) => app.saveSettings({ fontSize: Number(e.currentTarget.value) })}
        />
        <span class="value">{app.settings.fontSize}px</span>
      </div>
    </section>

    <section>
      <h3>Protection</h3>
      <p class="text">
        Your notes are encrypted on disk.
        {#if mode === "passphrase"}
          The key is locked with your passphrase, which Burreau asks for each time it opens.
        {:else}
          The key is kept in {keychainName}, so Burreau opens without asking.
        {/if}
      </p>
      <div class="buttons">
        <button class="btn" class:active={form === "passphrase"} onclick={() => openForm("passphrase")}>
          {mode === "passphrase" ? "Change passphrase" : "Use a passphrase instead"}
        </button>
        {#if mode === "passphrase"}
          <button class="btn" class:active={form === "keychain"} onclick={() => openForm("keychain")}>
            Stop asking for a passphrase
          </button>
        {/if}
        <button class="btn" class:active={form === "recovery"} onclick={() => openForm("recovery")}>
          Show recovery key
        </button>
        {#if mode === "passphrase"}
          <button class="btn" onclick={lockNow}><Icon name="lock" size={14} /> Lock now</button>
        {/if}
      </div>

      {#if form === "passphrase"}
        <form class="form" onsubmit={(e) => (e.preventDefault(), usePassphrase())}>
          {#if mode === "passphrase"}
            <input class="field" type="password" placeholder="Current passphrase" autocomplete="current-password" bind:value={current} />
          {/if}
          <input class="field" type="password" placeholder="New passphrase" autocomplete="new-password" bind:value={next} />
          <input class="field" type="password" placeholder="The same again" autocomplete="new-password" bind:value={again} />
          {#if next && nextProblem}<p class="hint">{nextProblem}</p>{/if}
          <button class="btn primary" disabled={busy || !!nextProblem || (mode === "passphrase" && !current)}>
            {mode === "passphrase" ? "Change passphrase" : "Use this passphrase"}
          </button>
        </form>
      {:else if form === "keychain"}
        <form class="form" onsubmit={(e) => (e.preventDefault(), useKeychain())}>
          <p class="hint">Burreau will keep the key in {keychainName} and open without asking.</p>
          <input class="field" type="password" placeholder="Current passphrase" autocomplete="current-password" bind:value={current} />
          <button class="btn primary" disabled={busy || !current}>Stop asking</button>
        </form>
      {:else if form === "recovery"}
        {#if shownKey}
          <div class="form">
            <div class="key">{keyLines(shownKey)}</div>
            <button class="btn" onclick={copyKey}><Icon name="copy" size={14} /> {copied ? "Copied" : "Copy"}</button>
          </div>
        {:else}
          <form class="form" onsubmit={(e) => (e.preventDefault(), showRecovery())}>
            <p class="hint">It opens your notes if you lose the passphrase or the keychain entry. Keep it private.</p>
            {#if mode === "passphrase"}
              <input class="field" type="password" placeholder="Current passphrase" autocomplete="current-password" bind:value={current} />
            {/if}
            <button class="btn primary" disabled={busy || (mode === "passphrase" && !current)}>Show it</button>
          </form>
        {/if}
      {/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </section>

    <section>
      <h3>Your notes</h3>
      <p class="text">Plain Markdown in, plain Markdown out. Tags and dates travel in each file's header.</p>
      <div class="buttons">
        <button class="btn" onclick={exportAll}><Icon name="export" size={14} /> Export everything…</button>
        <button class="btn" onclick={() => importNotes(false)}><Icon name="import" size={14} /> Import files…</button>
        <button class="btn" onclick={() => importNotes(true)}><Icon name="import" size={14} /> Import a folder…</button>
      </div>
    </section>

    <section class="about">
      <Logo size={40} />
      <p class="text">
        Burreau {app.status?.version ?? ""}. Say it like “burrow”.<br />
        Private, local, encrypted notes. MIT licensed.
      </p>
      <p class="notice">
        Built almost entirely by an AI (Claude), with a human deciding what to build. Read the code before trusting it with
        anything precious.
      </p>
      <button class="link" onclick={() => openLink(REPO)}>Source code on GitHub</button>
    </section>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: grid;
    place-items: center;
    padding: 24px;
    background: color-mix(in srgb, var(--text) 28%, transparent);
    animation: fade 0.14s var(--ease);
  }

  .sheet {
    width: min(600px, 100%);
    max-height: 100%;
    overflow-y: auto;
    background: var(--bg);
    border-radius: 14px;
    box-shadow: var(--shadow);
    padding: 6px 24px 22px;
  }

  header {
    position: sticky;
    top: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 0 6px;
    background: var(--bg);
  }

  h2 {
    margin: 0;
    font-size: 18px;
  }

  section {
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }

  section:first-of-type {
    border-top: 0;
  }

  h3 {
    margin: 0 0 10px;
    font-size: 12px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 8px 0;
  }

  .label {
    width: 120px;
    flex-shrink: 0;
  }

  .value {
    width: 40px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  input[type="range"] {
    flex: 1;
    accent-color: var(--accent);
  }

  .segmented {
    display: inline-flex;
    padding: 3px;
    border-radius: 9px;
    background: var(--panel-2);
  }

  .segmented button {
    border: 0;
    background: none;
    padding: 5px 12px;
    border-radius: 7px;
    color: var(--muted);
  }

  .segmented button.on {
    background: var(--bg);
    color: var(--text);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12);
  }

  .text {
    margin: 0 0 10px;
    color: var(--muted);
    line-height: 1.5;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .buttons .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .btn.active {
    border-color: var(--accent);
  }

  .form {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    margin-top: 12px;
    max-width: 380px;
  }

  .hint {
    margin: 0;
    color: var(--muted);
    font-size: 13px;
  }

  .key {
    white-space: pre;
    padding: 12px;
    border: 1.5px dashed var(--accent);
    border-radius: 9px;
    font-family: var(--font-mono);
    line-height: 1.7;
    user-select: all;
    -webkit-user-select: all;
  }

  .error {
    margin: 10px 0 0;
    color: var(--danger);
  }

  .about {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 6px;
  }

  .about .text {
    margin: 0;
  }

  .notice {
    margin: 0;
    font-size: 12.5px;
    color: var(--faint);
    max-width: 420px;
  }

  .link {
    border: 0;
    background: none;
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  @keyframes fade {
    from {
      opacity: 0;
    }
  }
</style>
