<script lang="ts">
  // The note editor and its selection bubble (bold, italic, link, checklist).
  import type { EditorView } from "@codemirror/view";
  import { untrack } from "svelte";

  import { makeLink, toggleChecklist, toggleWrap } from "../editor/commands";
  import { createEditor, refreshDecorations } from "../editor/setup";
  import { app } from "../lib/app.svelte";
  import { openLink } from "../lib/dialogs";
  import { mod } from "../lib/format";
  import Icon from "./Icon.svelte";

  let { id, readonly = false }: { id: string; readonly?: boolean } = $props();

  let host: HTMLDivElement | undefined = $state();
  let view = $state.raw<EditorView | null>(null);
  let bubble = $state<{ x: number; y: number } | null>(null);

  function placeBubble(v: EditorView) {
    const sel = v.state.selection.main;
    if (readonly || sel.empty || !v.hasFocus || !host) {
      bubble = null;
      return;
    }
    const start = v.coordsAtPos(sel.from);
    const end = v.coordsAtPos(sel.to);
    if (!start || !end) {
      bubble = null;
      return;
    }
    const box = host.getBoundingClientRect();
    const left = start.top === end.top ? (start.left + end.left) / 2 : start.left + 60;
    bubble = { x: Math.max(70, Math.min(box.width - 70, left - box.left)), y: start.top - box.top - 8 };
  }

  // One editor per note: rebuilt when the note changes, not on every save.
  $effect(() => {
    const noteId = id;
    const ro = readonly;
    if (!host) return;
    const note = untrack(() => app.note);
    if (!note || note.id !== noteId) return;
    const v = createEditor(
      host,
      note.body,
      {
        onChange: (doc) => app.edit(doc),
        onSelection: placeBubble,
        onEscape: () => {
          void app.flush();
          app.focusSearch++;
        },
        onTag: (name) => app.addTagFilter(name),
        onLink: (url) => void openLink(url),
        tagColour: (name) => untrack(() => app.tagColour(name)),
      },
      ro,
    );
    view = v;
    // A new note (title typed in search) continues below its title; others open at the top.
    if (app.freshId === note.id) {
      app.freshId = null;
      v.dispatch({ selection: { anchor: v.state.doc.length } });
    }
    return () => {
      view = null;
      bubble = null;
      v.destroy();
    };
  });

  // Focus only when asked after this editor exists (arrowing through search results must not
  // pull focus out of the search box).
  let seenFocus = untrack(() => app.focusEditor);
  $effect(() => {
    const ask = app.focusEditor;
    if (ask === seenFocus) return;
    seenFocus = ask;
    if (view && !readonly) {
      const v = view;
      requestAnimationFrame(() => v.focus());
    }
  });

  $effect(() => {
    void app.tags;
    if (view) refreshDecorations(view);
  });
</script>

<div class="editor" bind:this={host}>
  {#if bubble && view}
    {@const v = view}
    <div class="bubble" role="toolbar" aria-label="Format" style:left="{bubble.x}px" style:top="{bubble.y}px">
      <button title="Bold ({mod} B)" aria-label="Bold" onmousedown={(e) => (e.preventDefault(), toggleWrap(v, "**"))}>
        <Icon name="bold" size={16} />
      </button>
      <button title="Italic ({mod} I)" aria-label="Italic" onmousedown={(e) => (e.preventDefault(), toggleWrap(v, "*"))}>
        <Icon name="italic" size={16} />
      </button>
      <button title="Link" aria-label="Link" onmousedown={(e) => (e.preventDefault(), makeLink(v))}>
        <Icon name="link" size={16} />
      </button>
      <button
        title="Checklist ({mod} ⇧ C)"
        aria-label="Checklist"
        onmousedown={(e) => (e.preventDefault(), toggleChecklist(v))}
      >
        <Icon name="check" size={16} />
      </button>
    </div>
  {/if}
</div>

<style>
  .editor {
    position: relative;
    flex: 1;
    min-height: 0;
  }

  .bubble {
    position: absolute;
    z-index: 5;
    transform: translate(-50%, -100%);
    display: flex;
    gap: 2px;
    padding: 4px;
    border-radius: 9px;
    background: var(--text);
    box-shadow: var(--shadow);
    animation: pop 0.12s var(--ease);
  }

  .bubble button {
    display: grid;
    place-items: center;
    width: 30px;
    height: 28px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--bg);
  }

  .bubble button:hover {
    background: color-mix(in srgb, var(--bg) 18%, transparent);
  }

  @keyframes pop {
    from {
      opacity: 0;
      transform: translate(-50%, calc(-100% + 4px));
    }
  }
</style>
