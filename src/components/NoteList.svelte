<script lang="ts">
  // The list on the left. Virtualised: only the rows in view exist, so 10 000 notes cost the same
  // as 20.
  import { app } from "../lib/app.svelte";
  import { segments, shortDate } from "../lib/format";
  import Icon from "./Icon.svelte";
  import TagChip from "./TagChip.svelte";

  const ROW = 68;
  const OVERSCAN = 6;

  let scroller: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let height = $state(600);

  const noteRows = $derived(app.rows.filter((r) => r.kind === "note").length);
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW) - OVERSCAN));
  const last = $derived(Math.min(app.rows.length, Math.ceil((scrollTop + height) / ROW) + OVERSCAN));
  const visible = $derived(app.rows.slice(first, last).map((row, k) => ({ row, index: first + k })));
  const searching = $derived(app.searching);

  // Keep the highlighted row in view.
  $effect(() => {
    const top = app.cursor * ROW;
    if (!scroller) return;
    if (top < scroller.scrollTop) scroller.scrollTop = top;
    else if (top + ROW > scroller.scrollTop + scroller.clientHeight) scroller.scrollTop = top + ROW - scroller.clientHeight;
  });

  // Back to the top when the results change.
  $effect(() => {
    void app.query;
    void app.tagFilters;
    void app.trashView;
    if (scroller) scroller.scrollTop = 0;
  });
</script>

<nav class="list" aria-label="Notes">
  {#if !app.trashView && !searching && noteRows === 0 && !app.loading}
    <div class="empty">
      <p class="deadpan">Your bureau is empty.<br />Shall we begin?</p>
      <button class="btn primary" onclick={() => app.createNote()}>Write the first note</button>
    </div>
  {:else}
    {#if searching && noteRows === 0 && !app.loading}
      <p class="nothing">Nothing is filed under that.</p>
    {/if}
    <div
      class="scroller"
      bind:this={scroller}
      bind:clientHeight={height}
      onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
    >
      <div id="note-list" role="listbox" aria-label="Notes" style:height="{app.rows.length * ROW}px">
        {#each visible as { row, index } (row.kind === "note" ? row.hit.note.id : row.kind)}
          <div
            id="row-{index}"
            role="option"
            tabindex="-1"
            aria-selected={index === app.cursor}
            class="row {row.kind}"
            class:cursor={index === app.cursor}
            class:open={row.kind === "note" && row.hit.note.id === app.selectedId}
            style:transform="translateY({index * ROW}px)"
            onclick={() => app.activate(index, true)}
            onkeydown={(e) => e.key === "Enter" && app.activate(index, true)}
          >
            {#if row.kind === "note"}
              {@const n = row.hit.note}
              <div class="title">
                {#if n.pinned && !app.trashView}<span class="pin" title="Pinned"><Icon name="pin" size={13} /></span>{/if}
                <span class="text">{n.title || "Untitled"}</span>
              </div>
              <div class="snippet">
                {#each segments(row.hit.snippet) as s, i (i)}
                  {#if s.mark}<mark>{s.text}</mark>{:else}{s.text}{/if}
                {/each}
              </div>
              <div class="meta">
                <span class="date">
                  {app.trashView && n.deletedAt
                    ? `Deleted ${shortDate(n.deletedAt)}`
                    : app.range?.field === "updated"
                      ? `Edited ${shortDate(n.updatedAt)}`
                      : shortDate(n.createdAt)}
                </span>
                {#if row.hit.kind === "typo"}<span class="kind" title="Found allowing for a spelling mistake">similar spelling</span>{/if}
                {#if row.hit.kind === "related"}<span class="kind related" title="Doesn't contain your words, but is about the same thing"><Icon name="sparkle" size={11} />Related</span>{/if}
                {#each n.tags.slice(0, 3) as t (t.name)}
                  <TagChip
                    small
                    name={t.name}
                    colour={app.tagColour(t.name)}
                    onclick={(e) => {
                      e.stopPropagation();
                      app.addTagFilter(t.name);
                    }}
                  />
                {/each}
              </div>
            {:else if row.kind === "create"}
              <div class="create-line">
                <Icon name="new" size={16} />
                <span>Create “<strong>{row.text}</strong>”</span>
              </div>
            {:else}
              <div class="create-line trash-line">
                <Icon name="trash" size={16} />
                <span>Trash</span>
                <span class="count">{row.count}</span>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    </div>
  {/if}
</nav>

<style>
  .list {
    width: var(--list-w);
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--line);
    background: var(--panel);
    min-height: 0;
  }

  .scroller {
    flex: 1;
    overflow-y: auto;
    position: relative;
  }

  [role="listbox"] {
    position: relative;
  }

  .row {
    position: absolute;
    left: 6px;
    right: 6px;
    top: 4px;
    height: 64px;
    padding: 7px 10px;
    border-radius: 8px;
    cursor: default;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 1px;
    overflow: hidden;
  }

  .row:hover {
    background: var(--panel-2);
  }

  .row.open {
    background: var(--selected);
  }

  .row.cursor {
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--focus) 55%, transparent);
  }

  .title {
    display: flex;
    align-items: center;
    gap: 5px;
    font-weight: 650;
    font-size: 14px;
    min-width: 0;
  }

  .title .text,
  .snippet {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .pin {
    color: var(--accent);
    display: inline-flex;
  }

  .snippet {
    color: var(--muted);
    font-size: 13px;
    min-height: 1.3em;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--faint);
    min-width: 0;
    overflow: hidden;
  }

  .kind {
    font-style: italic;
  }

  .kind.related {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    font-style: normal;
    font-weight: 600;
    color: var(--accent);
  }

  .create-line {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--accent);
    font-size: 14px;
    min-width: 0;
  }

  .create-line span {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .trash-line {
    color: var(--muted);
  }

  .count {
    margin-left: auto;
    font-size: 12px;
    background: var(--panel-2);
    border-radius: 10px;
    padding: 0 8px;
  }

  .empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 16px;
    padding: 24px;
    text-align: center;
  }

  .deadpan {
    font-family: var(--font-note);
    font-size: 18px;
    color: var(--muted);
    margin: 0;
  }

  .nothing {
    margin: 14px 16px 0;
    color: var(--muted);
    font-family: var(--font-note);
    font-style: italic;
  }
</style>
