<script lang="ts">
  // The doorway mark and the "burr·eau" wordmark.
  let { size = 56, wordmark = true }: { size?: number; wordmark?: boolean } = $props();
</script>

<div class="logo">
  <img src="/logo.svg" width={size} height={size} alt="" />
  {#if wordmark}
    <span class="word" aria-label="Burreau">burr<span class="dot">·</span>eau</span>
  {/if}
</div>

<style>
  .logo {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .word {
    font-family: var(--font-note);
    font-size: 30px;
    letter-spacing: 0.01em;
    color: var(--text);
  }

  .dot {
    color: var(--accent);
    padding: 0 1px;
  }
</style>
