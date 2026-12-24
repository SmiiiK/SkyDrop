<script lang="ts">
  // Le nom de l'appareil, en haut : c'est toujours lui qui recevra.
  import type { Snippet } from "svelte";

  type Props = { name: string; status: string; online: boolean; children?: Snippet };
  let { name, status, online, children }: Props = $props();
</script>

<header>
  <h1><span class={["dot", { online }]}></span><span class="name">{name}</span>{@render children?.()}</h1>
  <p>{status}</p>
</header>

<style>
  header {
    position: absolute;
    inset: 34px 0 auto;
    text-align: center;
    pointer-events: none;
  }

  h1 {
    margin: 0;
    font-size: 19px;
    font-weight: 700;
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 8px;
    padding: 0 40px;
  }

  :global(.low) header {
    inset: 12px auto auto 16px;
    max-width: 250px;
    text-align: left;
  }

  :global(.low) h1 {
    justify-content: flex-start;
    padding: 0 24px 0 4px;
  }

  :global(.low) p {
    padding-left: 22px;
  }

  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  p {
    margin: 0;
    font-size: 13px;
    color: var(--ink-soft);
  }
</style>
