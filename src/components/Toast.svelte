<script lang="ts">
  import { app } from "../lib/app.svelte";
</script>

<div class="region" role="status" aria-live="polite">
  {#if app.toast}
    <div class="toast">
      <span>{app.toast.text}</span>
      {#if app.toast.action}
        <button
          onclick={() => {
            app.toast?.action?.run();
            app.toast = null;
          }}>{app.toast.action.label}</button
        >
      {/if}
    </div>
  {/if}
</div>

<style>
  .region {
    position: fixed;
    left: 50%;
    bottom: 20px;
    transform: translateX(-50%);
    z-index: 50;
    pointer-events: none;
  }

  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: min(560px, 90vw);
    padding: 10px 14px;
    border-radius: 10px;
    background: var(--text);
    color: var(--bg);
    box-shadow: var(--shadow);
    animation: rise 0.18s var(--ease);
  }

  button {
    border: 0;
    background: none;
    color: var(--mark);
    font-weight: 700;
    padding: 2px 4px;
  }

  @keyframes rise {
    from {
      transform: translateY(8px);
      opacity: 0;
    }
  }
</style>
