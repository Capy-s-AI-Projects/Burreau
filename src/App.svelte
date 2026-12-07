<script lang="ts">
  import { onMount } from "svelte";

  import Mesh from "./components/Mesh.svelte";
  import NoteList from "./components/NoteList.svelte";
  import NoteView from "./components/NoteView.svelte";
  import Settings from "./components/Settings.svelte";
  import Toast from "./components/Toast.svelte";
  import TopBar from "./components/TopBar.svelte";
  import Unlock from "./components/Unlock.svelte";
  import { app } from "./lib/app.svelte";

  let prefersDark = $state(false);

  onMount(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    prefersDark = mq.matches;
    const onChange = (e: MediaQueryListEvent) => (prefersDark = e.matches);
    mq.addEventListener("change", onChange);
    void app.start();
    // Save before the window goes away.
    const beforeUnload = () => void app.flush();
    window.addEventListener("beforeunload", beforeUnload);
    return () => {
      mq.removeEventListener("change", onChange);
      window.removeEventListener("beforeunload", beforeUnload);
    };
  });

  $effect(() => {
    const t = app.settings.theme;
    const dark = t === "dark" || (t === "system" && prefersDark);
    document.documentElement.dataset.theme = dark ? "dark" : "light";
    document.documentElement.style.setProperty("--note-size", `${app.settings.fontSize}px`);
  });

  const unlocked = $derived(app.status?.unlocked === true);

  function onKey(e: KeyboardEvent) {
    if (!unlocked) return;
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key.toLowerCase() === "k") {
      e.preventDefault();
      app.settingsOpen = false;
      app.focusSearch++;
    } else if (mod && e.key.toLowerCase() === "n" && !e.shiftKey) {
      e.preventDefault();
      app.settingsOpen = false;
      void app.createNote();
    } else if (mod && e.key === "Backspace" && app.note && !app.trashView) {
      e.preventDefault();
      void app.trashCurrent();
    } else if (mod && e.key === ",") {
      e.preventDefault();
      app.settingsOpen = !app.settingsOpen;
    } else if (mod && e.key === "\\") {
      e.preventDefault();
      void app.saveSettings({ listCollapsed: !app.settings.listCollapsed });
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if app.status === null}
  <div class="splash" aria-busy="true"></div>
{:else if !unlocked}
  <Unlock />
{:else}
  <div class="shell" class:collapsed={app.settings.listCollapsed}>
    <TopBar />
    <div class="panes">
      {#if app.meshOpen}
        <Mesh />
      {:else}
        {#if !app.settings.listCollapsed}
          <NoteList />
        {/if}
        <NoteView />
      {/if}
    </div>
  </div>
  {#if app.settingsOpen}
    <Settings />
  {/if}
{/if}

<Toast />

<style>
  .splash {
    height: 100%;
    background: var(--bg);
  }

  .shell {
    display: grid;
    grid-template-rows: var(--topbar-h) 1fr;
    height: 100%;
  }

  .panes {
    display: flex;
    min-height: 0;
  }
</style>
