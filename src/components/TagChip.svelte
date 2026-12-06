<script lang="ts">
  import type { TagColour } from "../lib/types";
  import Icon from "./Icon.svelte";

  let {
    name,
    colour = null,
    onclick,
    onremove,
    small = false,
  }: {
    name: string;
    colour?: TagColour | null;
    onclick?: (e: MouseEvent) => void;
    onremove?: () => void;
    small?: boolean;
  } = $props();
</script>

<span class="chip {colour ? `tag-${colour}` : ''}" class:small>
  {#if onclick}
    <button class="name" onclick={onclick} title="#{name}">#{name}</button>
  {:else}
    <span class="name">#{name}</span>
  {/if}
  {#if onremove}
    <button class="x" aria-label="Remove #{name}" onclick={onremove}><Icon name="close" size={12} /></button>
  {/if}
</span>

<style>
  .chip {
    --c: var(--tag, var(--muted));
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    height: 24px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--c) 14%, transparent);
    color: var(--c);
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .chip.small {
    height: 20px;
    font-size: 11.5px;
  }

  .name {
    border: 0;
    background: none;
    color: inherit;
    font-weight: inherit;
    padding: 0 9px;
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .small .name {
    padding: 0 7px;
  }

  button.name:hover {
    text-decoration: underline;
  }

  .x {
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

  .x:hover {
    opacity: 1;
  }
</style>
