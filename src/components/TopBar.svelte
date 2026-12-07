<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { confirmAsk } from "../lib/dialogs";
  import { isMac, mod, rangeLabel } from "../lib/format";
  import Calendar from "./Calendar.svelte";
  import Icon from "./Icon.svelte";
  import TagChip from "./TagChip.svelte";

  let input: HTMLInputElement | undefined = $state();
  let calendarOpen = $state(false);
  let searchBox: HTMLElement | undefined = $state();

  // Close the calendar on a click outside it.
  $effect(() => {
    if (!calendarOpen) return;
    const away = (e: PointerEvent) => {
      if (searchBox && !searchBox.contains(e.target as Node)) calendarOpen = false;
    };
    window.addEventListener("pointerdown", away, true);
    return () => window.removeEventListener("pointerdown", away, true);
  });

  $effect(() => {
    if (app.focusSearch && input) {
      input.focus();
      input.select();
    }
  });

  async function emptyTrash() {
    const n = app.trashCount;
    const ok = await confirmAsk(
      `Delete ${n === 1 ? "the note" : `all ${n} notes`} in the Trash for good? This can't be undone.`,
      "Empty Trash",
    );
    if (ok) await app.emptyTrash();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      app.moveCursor(1);
      void app.activate(app.cursor, false);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      app.moveCursor(-1);
      void app.activate(app.cursor, false);
    } else if (e.key === "Enter") {
      e.preventDefault();
      // Act on the results for what is typed now, not on the ones still showing.
      void app.settled().then(() => app.activate(app.cursor, true));
    } else if (e.key === "Escape") {
      e.preventDefault(); // the search box would also clear itself
      if (calendarOpen) calendarOpen = false;
      else if (app.query) app.setQuery("");
      else if (app.range) app.setDateRange(null);
      else if (app.tagFilters.length) app.tagFilters.forEach((t) => app.removeTagFilter(t));
      else if (app.meshOpen) app.meshOpen = false;
      else if (app.trashView) void app.showTrash(false);
    } else if (e.key === "Backspace" && !app.query && app.range) {
      app.setDateRange(null);
    } else if (e.key === "Backspace" && !app.query && app.tagFilters.length) {
      app.removeTagFilter(app.tagFilters[app.tagFilters.length - 1]);
    }
  }
</script>

<header class="topbar" class:mac={isMac} data-tauri-drag-region>
  <button
    class="icon-btn"
    title={app.settings.listCollapsed ? `Show the list (${mod} \\)` : `Hide the list (${mod} \\)`}
    aria-label={app.settings.listCollapsed ? "Show the list" : "Hide the list"}
    onclick={() => app.saveSettings({ listCollapsed: !app.settings.listCollapsed })}
  >
    <Icon name="sidebar" />
  </button>

  {#if app.trashView}
    <div class="trash-title">
      <button class="icon-btn" aria-label="Back to notes" title="Back to notes" onclick={() => app.showTrash(false)}>
        <Icon name="back" />
      </button>
      <span>Trash</span>
      <span class="hint">Notes are deleted for good after 30 days.</span>
      {#if app.trashCount > 0}
        <button class="btn danger empty" onclick={emptyTrash}>Empty Trash</button>
      {/if}
    </div>
  {:else}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="search" title="Search ({mod} K)" bind:this={searchBox} onclick={(e) => e.target === searchBox && input?.focus()}>
      <Icon name="search" />
      {#each app.tagFilters as tag (tag)}
        <TagChip name={tag} colour={app.tagColour(tag)} onremove={() => app.removeTagFilter(tag)} />
      {/each}
      {#if app.range}
        <span class="date-chip" title={app.date && !app.dateManual ? `From “${app.date.phrase}”` : undefined}>
          <button
            class="name"
            aria-haspopup="dialog"
            aria-expanded={calendarOpen}
            onclick={() => (calendarOpen = !calendarOpen)}
            ><Icon name="calendar" size={13} />{app.dateField === "updated" ? "edited " : ""}{rangeLabel(app.range)}</button
          >
          <button
            class="x"
            aria-label={app.dateManual ? "Remove the date filter" : `Search for “${app.date?.phrase}” as words`}
            title={app.dateManual ? "Remove the date filter" : "Search these words instead of dates"}
            onclick={() => (app.dismissDate(), app.focusSearch++)}><Icon name="close" size={12} /></button
          >
        </span>
      {/if}
      <input
        bind:this={input}
        type="search"
        placeholder={app.tagFilters.length ? "Search these notes" : "Search your notes, or type a title"}
        aria-label="Search notes"
        aria-controls="note-list"
        aria-activedescendant={app.rows.length ? `row-${app.cursor}` : undefined}
        autocomplete="off"
        spellcheck="false"
        value={app.query}
        oninput={(e) => app.setQuery(e.currentTarget.value)}
        onkeydown={onKey}
      />
      {#if app.query}
        <button class="clear" aria-label="Clear search" onclick={() => (app.setQuery(""), app.focusSearch++)}>
          <Icon name="close" size={14} />
        </button>
      {/if}
      {#if !app.range}
        <button
          class="cal"
          title="Filter by date"
          aria-label="Filter by date"
          aria-haspopup="dialog"
          aria-expanded={calendarOpen}
          onclick={() => (calendarOpen = !calendarOpen)}><Icon name="calendar" size={16} /></button
        >
      {/if}
      {#if calendarOpen}
        <Calendar onclose={() => ((calendarOpen = false), app.focusSearch++)} />
      {/if}
    </div>
  {/if}

  <div class="actions">
    {#if app.status?.meaning}
      <button
        class="icon-btn"
        class:on={app.meshOpen}
        title={app.meshOpen ? "Back to the note" : "Map of your notes"}
        aria-label="Map of your notes"
        aria-pressed={app.meshOpen}
        onclick={() => (app.meshOpen = !app.meshOpen)}
      >
        <Icon name="mesh" />
      </button>
    {/if}
    <button class="icon-btn" title="New note ({mod} N)" aria-label="New note" onclick={() => app.createNote()}>
      <Icon name="new" />
    </button>
    <button class="icon-btn" title="Settings ({mod} ,)" aria-label="Settings" onclick={() => (app.settingsOpen = true)}>
      <Icon name="settings" />
    </button>
  </div>
</header>

<style>
  .topbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px;
    border-bottom: 1px solid var(--line);
    background: var(--panel);
  }

  /* Room for the window buttons (the title bar is drawn by the app on macOS). */
  .topbar.mac {
    padding-left: 80px;
  }

  .search {
    position: relative;
    flex: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 720px;
    margin: 0 auto;
    height: 34px;
    padding: 0 10px;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 9px;
    color: var(--muted);
    cursor: text;
  }

  .search:focus-within {
    border-color: var(--focus);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--focus) 18%, transparent);
  }

  input {
    flex: 1;
    min-width: 80px;
    border: 0;
    background: transparent;
    outline: none;
    font-size: 14.5px;
    color: var(--text);
    user-select: text;
    -webkit-user-select: text;
  }

  input::-webkit-search-cancel-button {
    display: none;
  }

  input::placeholder {
    color: var(--faint);
  }

  .clear {
    border: 0;
    background: var(--panel-2);
    border-radius: 50%;
    width: 20px;
    height: 20px;
    display: grid;
    place-items: center;
    color: var(--muted);
  }

  .cal {
    border: 0;
    background: none;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--faint);
  }

  .cal:hover,
  .cal[aria-expanded="true"] {
    color: var(--text);
    background: var(--panel-2);
  }

  .date-chip {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    height: 24px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    color: var(--accent);
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .date-chip .name {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    border: 0;
    background: none;
    color: inherit;
    font-weight: inherit;
    padding: 0 9px;
  }

  .date-chip .name:hover {
    text-decoration: underline;
  }

  .date-chip .x {
    border: 0;
    background: none;
    color: inherit;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    margin-left: -6px;
    border-radius: 50%;
    opacity: 0.75;
  }

  .date-chip .x:hover {
    opacity: 1;
  }

  .icon-btn.on {
    color: var(--accent);
    background: var(--panel-2);
  }

  .trash-title {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 600;
  }

  .empty {
    margin-left: auto;
    padding: 4px 12px;
    font-size: 13px;
  }

  .hint {
    font-weight: 400;
    color: var(--muted);
    font-size: 13px;
  }

  .actions {
    display: flex;
    gap: 2px;
  }
</style>
