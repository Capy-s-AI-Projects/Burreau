<script lang="ts">
  // First run (choose how the key is kept, then see the recovery key once), and unlocking.
  import { app, describe } from "../lib/app.svelte";
  import { api, toCmdError } from "../lib/api";
  import { copyText } from "../lib/dialogs";
  import { keyLines, keychainName } from "../lib/format";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";

  const MIN_PASSPHRASE = 8;

  type Step = "welcome" | "recovery" | "unlock" | "recover";

  const vault = $derived(app.status?.vault ?? "none");
  let step = $state<Step>(app.status?.vault === "none" ? "welcome" : "unlock");

  let method = $state<"keychain" | "passphrase">("keychain");
  let passphrase = $state("");
  let confirm = $state("");
  let recoveryKey = $state("");
  let saved = $state(false);
  let copied = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(app.error);

  const passphraseProblem = $derived(
    method !== "passphrase"
      ? null
      : passphrase.length < MIN_PASSPHRASE
        ? `At least ${MIN_PASSPHRASE} characters.`
        : passphrase !== confirm
          ? "The two passphrases don't match."
          : null,
  );

  function go(s: Step) {
    step = s;
    error = null;
    passphrase = "";
    confirm = "";
    recoveryKey = "";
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

  const create = () =>
    attempt(async () => {
      if (passphraseProblem) return;
      recoveryKey = await api.createVault(method === "passphrase" ? passphrase : null);
      passphrase = "";
      confirm = "";
      step = "recovery";
    });

  const finish = () =>
    attempt(async () => {
      recoveryKey = "";
      app.error = null;
      await app.afterUnlock();
    });

  const unlock = () =>
    attempt(async () => {
      if (vault === "passphrase") {
        await api.unlock({ method: "passphrase", passphrase });
      } else {
        await api.unlock({ method: "keychain" });
      }
      passphrase = "";
      app.error = null;
      await app.afterUnlock();
    });

  const recover = () =>
    attempt(async () => {
      if (passphraseProblem) return;
      await api.unlock({
        method: "recoveryKey",
        recoveryKey: recoveryKey.trim(),
        newPassphrase: method === "passphrase" ? passphrase : null,
      });
      go("unlock");
      app.error = null;
      await app.afterUnlock();
      app.showToast({ text: "Unlocked. Your notes are protected again, the way you chose." });
    });

  async function copy() {
    copied = await copyText(recoveryKey);
    if (copied) setTimeout(() => (copied = false), 2000);
  }
</script>

{#snippet protectionChoice()}
  <fieldset class="choices">
    <legend class="visually-hidden">How to keep the key</legend>
    <label class="choice" class:on={method === "keychain"}>
      <input type="radio" bind:group={method} value="keychain" />
      <span class="choice-title"><Icon name="key" size={16} /> Keep the key in {keychainName}</span>
      <span class="choice-text">Burreau opens without asking, like any app. Recommended.</span>
    </label>
    <label class="choice" class:on={method === "passphrase"}>
      <input type="radio" bind:group={method} value="passphrase" />
      <span class="choice-title"><Icon name="lock" size={16} /> Ask for a passphrase</span>
      <span class="choice-text">Every time Burreau opens. Safer if others use this computer.</span>
    </label>
  </fieldset>
  {#if method === "passphrase"}
    <div class="fields">
      <input
        class="field"
        type="password"
        placeholder="Passphrase"
        autocomplete="new-password"
        aria-label="Passphrase"
        bind:value={passphrase}
      />
      <input
        class="field"
        type="password"
        placeholder="The same again"
        autocomplete="new-password"
        aria-label="Confirm passphrase"
        bind:value={confirm}
      />
      {#if passphrase && passphraseProblem}<p class="note">{passphraseProblem}</p>{/if}
    </div>
  {/if}
{/snippet}

<div class="screen" data-tauri-drag-region>
  <div class="card">
    <Logo size={60} />

    {#if step === "welcome"}
      <h1>Good day. Let's file some notes.</h1>
      <p class="lead">
        Everything you write stays on this computer, encrypted. First, decide where the key lives.
      </p>
      <form onsubmit={(e) => (e.preventDefault(), create())}>
        {@render protectionChoice()}
        <button class="btn primary wide" disabled={busy || !!passphraseProblem}>
          {busy ? "Setting up…" : "Open the bureau"}
        </button>
      </form>
    {:else if step === "recovery"}
      <h1>Your recovery key</h1>
      <p class="lead">
        If {app.status?.vault === "passphrase" || method === "passphrase"
          ? "you forget your passphrase"
          : "this computer's keychain is reset"}, this is the only way back into your notes. Nobody else
        has a copy, us included. Print it or write it down, and keep it somewhere safe.
      </p>
      <div class="key" aria-label="Recovery key">{keyLines(recoveryKey)}</div>
      <button class="btn copy" onclick={copy}>
        <Icon name="copy" size={15} />
        {copied ? "Copied" : "Copy"}
      </button>
      <label class="check">
        <input type="checkbox" bind:checked={saved} />
        I've put it somewhere safe.
      </label>
      <button class="btn primary wide" disabled={!saved || busy} onclick={finish}>Continue</button>
      <p class="note">You can see it again later in Settings.</p>
    {:else if step === "unlock"}
      {#if vault === "passphrase"}
        <h1>Welcome back.</h1>
        <form onsubmit={(e) => (e.preventDefault(), unlock())}>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="field"
            type="password"
            placeholder="Passphrase"
            autocomplete="current-password"
            aria-label="Passphrase"
            autofocus
            bind:value={passphrase}
          />
          <button class="btn primary wide" disabled={busy || !passphrase}>
            {busy ? "Unlocking…" : "Unlock"}
          </button>
        </form>
      {:else}
        <h1>The bureau is locked.</h1>
        <p class="lead">Burreau keeps its key in {keychainName}.</p>
        <button class="btn primary wide" disabled={busy} onclick={unlock}>
          {busy ? "Unlocking…" : "Try again"}
        </button>
      {/if}
      <button class="link" onclick={() => go("recover")}>Use the recovery key instead</button>
    {:else}
      <h1>Use your recovery key</h1>
      <p class="lead">The 64 characters you saved when you set up Burreau. Spaces and dashes don't matter.</p>
      <form onsubmit={(e) => (e.preventDefault(), recover())}>
        <textarea
          class="field mono"
          rows="3"
          spellcheck="false"
          autocomplete="off"
          aria-label="Recovery key"
          placeholder="A1B2-C3D4-…"
          bind:value={recoveryKey}
        ></textarea>
        <p class="sub">Then keep the key:</p>
        {@render protectionChoice()}
        <button class="btn primary wide" disabled={busy || !recoveryKey.trim() || !!passphraseProblem}>
          {busy ? "Unlocking…" : "Unlock"}
        </button>
      </form>
      <button class="link" onclick={() => go("unlock")}>Back</button>
    {/if}

    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
  </div>
</div>

<style>
  .screen {
    height: 100%;
    display: grid;
    place-items: center;
    padding: 40px 20px;
    overflow-y: auto;
    background: radial-gradient(ellipse at top, var(--panel), var(--bg) 70%);
  }

  .card {
    width: min(460px, 100%);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    text-align: center;
  }

  h1 {
    margin: 6px 0 0;
    font-family: var(--font-note);
    font-size: 26px;
    font-weight: 600;
  }

  .lead {
    margin: 0;
    color: var(--muted);
    line-height: 1.55;
  }

  form {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .choices {
    border: 0;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .choice {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 12px 14px;
    border: 1.5px solid var(--line);
    border-radius: 10px;
    text-align: left;
    cursor: pointer;
    background: var(--bg);
  }

  .choice.on {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 6%, var(--bg));
  }

  .choice input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }

  .choice:has(input:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }

  .choice-title {
    display: flex;
    align-items: center;
    gap: 7px;
    font-weight: 600;
  }

  .choice-text {
    color: var(--muted);
    font-size: 13px;
    padding-left: 23px;
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .wide {
    width: 100%;
    padding: 10px;
    font-size: 15px;
  }

  .key {
    white-space: pre;
    width: 100%;
    padding: 14px;
    border: 1.5px dashed var(--accent);
    border-radius: 10px;
    background: var(--bg);
    font-family: var(--font-mono);
    font-size: 15px;
    line-height: 1.7;
    word-spacing: 0.2em;
    user-select: all;
    -webkit-user-select: all;
  }

  .copy {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .mono {
    font-family: var(--font-mono);
    resize: none;
  }

  .sub {
    margin: 4px 0 -4px;
    text-align: left;
    color: var(--muted);
    font-size: 13px;
  }

  .note {
    margin: 0;
    color: var(--muted);
    font-size: 13px;
    text-align: left;
  }

  .link {
    border: 0;
    background: none;
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .error {
    margin: 0;
    padding: 9px 12px;
    border-radius: 8px;
    width: 100%;
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
  }
</style>
