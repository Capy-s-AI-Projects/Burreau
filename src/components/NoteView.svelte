<script lang="ts">
  // The open note: its date, pin, tags and menu above the editor. In the Trash it is read-only.
  import { app } from "../lib/app.svelte";
  import { api } from "../lib/api";
  import { confirmAsk, savePath } from "../lib/dialogs";
  import { longDate, mod, shortDate } from "../lib/format";
  import { TAG_COLOURS, type TagColour, type TagRef } from "../lib/types";
  import Editor from "./Editor.svelte";
  import Icon from "./Icon.svelte";
  import TagChip from "./TagChip.svelte";

  let menuOpen = $state(false);
  let adding = $state(false);
  let newTag = $state("");
  let tagInput: HTMLInputElement | undefined = $state();
  /** The tag whose popover (colour, filter, remove) is open. */
  let tagMenu = $state<TagRef | null>(null);

  const note = $derived(app.note);
  const inTrash = $derived(note?.deletedAt != null);

  // Close the menus when the note changes.
  $effect(() => {
    void note?.id;
    menuOpen = false;
    adding = false;
    tagMenu = null;
  });

  $effect(() => {
    if (adding && tagInput) tagInput.focus();
  });

  async function submitTag() {
    const name = newTag.trim().replace(/^#/, "");
    newTag = "";
    adding = false;
    if (name) await app.addTag(name);
  }

  async function exportNote() {
    menuOpen = false;
    const n = note;
    if (!n) return;
    await app.flush();
    const safe = (n.title || "Untitled").replace(/[\\/:*?"<>|#\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim();
    const path = await savePath(`${safe.slice(0, 80) || "Untitled"}.md`, "md", "Markdown");
    if (!path) return;
    try {
      await api.exportNote(n.id, path);
      app.showToast({ text: "Saved as Markdown." });
    } catch (e) {
      app.showError(e);
    }
  }

  async function deleteForever() {
    const n = note;
    if (!n) return;
    const ok = await confirmAsk(
      `Delete “${n.title || "Untitled"}” for good? This can't be undone.`,
      "Delete forever",
    );
    if (ok) await app.deleteForever(n.id);
  }

  function setColour(t: TagRef, c: TagColour | null) {
    tagMenu = null;
    void app.setTagColour(t.name, c);
  }

  function onWindowClick(e: MouseEvent) {
    const el = e.target as HTMLElement;
    if (!el.closest(".menu-wrap")) menuOpen = false;
    if (!el.closest(".tag-wrap")) tagMenu = null;
  }

  function onWindowKey(e: KeyboardEvent) {
    if (e.key === "Escape" && (menuOpen || tagMenu)) {
      menuOpen = false;
      tagMenu = null;
      e.stopPropagation();
    }
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onWindowKey} />

<main class="view">
  {#if note}
    {#if inTrash}
      <div class="trash-banner">
        <span>This note is in the Trash{note.deletedAt ? ` since ${shortDate(note.deletedAt)}` : ""}.</span>
        <button class="btn" onclick={() => app.restore(note.id)}>
          <Icon name="restore" size={15} /> Restore
        </button>
        <button class="btn danger" onclick={deleteForever}>Delete forever</button>
      </div>
    {/if}

    <div class="head">
      <span class="date" title="Last changed {longDate(note.updatedAt)}">{longDate(note.createdAt)}</span>

      <div class="tags">
        {#each note.tags as t (t.name)}
          <span class="tag-wrap">
            <TagChip
              name={t.name}
              colour={app.tagColour(t.name)}
              onclick={() => (tagMenu = tagMenu?.name === t.name ? null : t)}
            />
            {#if tagMenu?.name === t.name}
              <div class="popover" role="dialog" aria-label="Tag #{t.name}">
                <div class="swatches" role="group" aria-label="Colour">
                  <button
                    class="swatch none"
                    class:on={!app.tagColour(t.name)}
                    title="No colour"
                    aria-label="No colour"
                    onclick={() => setColour(t, null)}
                  ></button>
                  {#each TAG_COLOURS as c (c)}
                    <button
                      class="swatch tag-{c}"
                      class:on={app.tagColour(t.name) === c}
                      title={c}
                      aria-label={c}
                      onclick={() => setColour(t, c)}
                    ></button>
                  {/each}
                </div>
                <button class="item" onclick={() => ((tagMenu = null), app.addTagFilter(t.name))}>
                  <Icon name="search" size={15} /> Show notes tagged #{t.name}
                </button>
                {#if !inTrash}
                  {#if t.inline}
                    <p class="hint">Written in the note. Delete “#{t.name}” from the text to untag it.</p>
                  {:else}
                    <button class="item" onclick={() => ((tagMenu = null), app.removeTag(t.name))}>
                      <Icon name="close" size={15} /> Remove from this note
                    </button>
                  {/if}
                {/if}
              </div>
            {/if}
          </span>
        {/each}
        {#if !inTrash}
          {#if adding}
            <input
              bind:this={tagInput}
              bind:value={newTag}
              class="tag-input"
              placeholder="tag name"
              aria-label="New tag"
              list="known-tags"
              onkeydown={(e) => {
                if (e.key === "Enter") void submitTag();
                else if (e.key === "Escape") ((adding = false), (newTag = ""), e.stopPropagation());
              }}
              onblur={() => void submitTag()}
            />
            <datalist id="known-tags">
              {#each app.tags as t (t.name)}<option value={t.name}></option>{/each}
            </datalist>
          {:else}
            <button class="add-tag" onclick={() => (adding = true)} title="Add a tag (or type #tag in the note)">
              <Icon name="tag" size={14} /> Tag
            </button>
          {/if}
        {/if}
      </div>

      {#if !inTrash}
        <button
          class="icon-btn"
          class:pinned={note.pinned}
          title={note.pinned ? "Unpin" : "Pin to the top"}
          aria-label={note.pinned ? "Unpin" : "Pin"}
          aria-pressed={note.pinned}
          onclick={() => app.togglePin()}
        >
          <Icon name="pin" />
        </button>
        <div class="menu-wrap">
          <button
            class="icon-btn"
            title="More"
            aria-label="More"
            aria-haspopup="menu"
            aria-expanded={menuOpen}
            onclick={() => (menuOpen = !menuOpen)}
          >
            <Icon name="more" />
          </button>
          {#if menuOpen}
            <div class="menu" role="menu">
              <button role="menuitem" class="item" onclick={() => ((menuOpen = false), app.togglePin())}>
                <Icon name="pin" size={15} />
                {note.pinned ? "Unpin" : "Pin to the top"}
              </button>
              <button role="menuitem" class="item" onclick={() => ((menuOpen = false), (adding = true))}>
                <Icon name="tag" size={15} /> Add a tag
              </button>
              <button role="menuitem" class="item" onclick={exportNote}>
                <Icon name="export" size={15} /> Export as Markdown…
              </button>
              <hr />
              <button role="menuitem" class="item danger" onclick={() => ((menuOpen = false), app.trashCurrent())}>
                <Icon name="trash" size={15} /> Move to Trash <kbd>{mod} ⌫</kbd>
              </button>
            </div>
          {/if}
        </div>
      {/if}
    </div>

    <Editor id={note.id} readonly={inTrash} />
    {#if app.related.length && !inTrash}
      <nav class="related" aria-label="Related notes">
        <span class="label"><Icon name="sparkle" size={12} /> Related</span>
        {#each app.related as r, i (r.note.id)}
          {#if i > 0}<span class="dot" aria-hidden="true">·</span>{/if}
          <button title={r.snippet} onclick={() => app.show(r.note.id)}>{r.note.title || "Untitled"}</button>
        {/each}
      </nav>
    {/if}
  {:else}
    <div class="empty">
      <p>
        {#if app.trashView}
          The Trash is empty.
        {:else}
          Nothing open.<br /><span>Pick a note, or press {mod} N to start one.</span>
        {/if}
      </p>
    </div>
  {/if}
</main>

<style>
  .view {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .related {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 8px 22px 10px;
    border-top: 1px solid var(--line);
    font-size: 12.5px;
    color: var(--faint);
    white-space: nowrap;
    overflow: hidden;
  }

  .related .label {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .related button {
    border: 0;
    background: none;
    padding: 0;
    color: var(--muted);
    font-size: inherit;
    min-width: 0;
    max-width: 30ch;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .related button:hover {
    color: var(--accent);
    text-decoration: underline;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px 4px 22px;
    min-height: 46px;
  }

  .date {
    color: var(--faint);
    font-size: 12.5px;
    white-space: nowrap;
  }

  .tags {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }

  .tag-wrap,
  .menu-wrap {
    position: relative;
  }

  .add-tag {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 9px;
    border: 1px dashed var(--line);
    border-radius: 12px;
    background: none;
    color: var(--faint);
    font-size: 12.5px;
  }

  .add-tag:hover {
    color: var(--text);
    border-color: var(--muted);
  }

  .tag-input {
    height: 24px;
    width: 130px;
    border: 1px solid var(--focus);
    border-radius: 12px;
    padding: 0 10px;
    background: var(--bg);
    font-size: 12.5px;
    outline: none;
    user-select: text;
    -webkit-user-select: text;
  }

  .icon-btn.pinned {
    color: var(--accent);
  }

  .menu,
  .popover {
    position: absolute;
    z-index: 20;
    top: calc(100% + 6px);
    min-width: 220px;
    padding: 5px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg);
    box-shadow: var(--shadow);
    animation: drop 0.12s var(--ease);
  }

  .menu {
    right: 0;
  }

  .popover {
    left: 0;
    width: 250px;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 7px 9px;
    border: 0;
    border-radius: 7px;
    background: none;
    text-align: left;
    font-size: 13.5px;
  }

  .item:hover {
    background: var(--panel-2);
  }

  .item.danger {
    color: var(--danger);
  }

  kbd {
    margin-left: auto;
    font: inherit;
    font-size: 12px;
    color: var(--faint);
  }

  hr {
    border: 0;
    border-top: 1px solid var(--line);
    margin: 4px 2px;
  }

  .swatches {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    gap: 6px;
    padding: 6px 6px 8px;
  }

  .swatch {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: 2px solid transparent;
    background: var(--tag);
    padding: 0;
  }

  .swatch.none {
    background: linear-gradient(135deg, transparent 45%, var(--danger) 45% 55%, transparent 55%), var(--panel);
    border-color: var(--line);
  }

  .swatch.on {
    box-shadow: 0 0 0 2px var(--bg), 0 0 0 4px var(--text);
  }

  .hint {
    margin: 4px 9px 6px;
    color: var(--muted);
    font-size: 12.5px;
  }

  .trash-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 22px;
    background: var(--panel);
    border-bottom: 1px solid var(--line);
    color: var(--muted);
  }

  .trash-banner span {
    flex: 1;
  }

  .trash-banner .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 12px;
  }

  .empty {
    flex: 1;
    display: grid;
    place-items: center;
    text-align: center;
    font-family: var(--font-note);
    font-size: 18px;
    color: var(--faint);
  }

  .empty span {
    font-size: 14px;
    font-family: var(--font-ui);
  }

  @keyframes drop {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
</style>
