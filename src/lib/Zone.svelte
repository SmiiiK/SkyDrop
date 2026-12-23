<script lang="ts">
  // Le cadre en pointillés du milieu.
  import type { Snippet } from "svelte";

  let { dragging = false, children }: { dragging?: boolean; children: Snippet } = $props();
</script>

<div class={["zone", { dragging }]}>{@render children()}</div>

<style>
  .zone {
    position: relative;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 0 16px;
    text-align: center;
    border: 2px dashed color-mix(in srgb, var(--ink) 28%, transparent);
    border-radius: 28px;
    transition:
      border-color 0.2s,
      background 0.2s;
  }

  .dragging {
    justify-content: flex-end;
    padding-bottom: 26px;
    border-color: var(--accent);
    background: color-mix(in srgb, var(--card) 45%, transparent);
  }

  .zone > :global(strong) {
    font-size: 17px;
  }

  .zone > :global(span) {
    color: var(--ink-soft);
  }

  .zone > :global(.pill),
  .zone > :global(.link) {
    margin-top: 8px;
  }
</style>
