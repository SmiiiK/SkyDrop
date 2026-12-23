<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { onMount, tick } from "svelte";
  import { api, type Snapshot } from "./lib/api";
  import Desk from "./lib/Desk.svelte";
  import Pairing from "./lib/Pairing.svelte";
  import Sky from "./lib/Sky.svelte";
  import type { Note, Transfer } from "./lib/transfer";

  let snap = $state<Snapshot | null>(null);
  let desk = $state<Desk>();

  onMount(() => {
    const pause = () => document.documentElement.classList.toggle("paused", document.hidden);
    document.addEventListener("visibilitychange", pause);
    const stops = [
      listen<Snapshot>("state", (e) => (snap = e.payload)),
      listen<Transfer>("transfer", (e) => desk?.update(e.payload)),
      listen<Note>("note", (e) => desk?.receive(e.payload)),
      getCurrentWebview().onDragDropEvent(({ payload: p }) => {
        if (p.type === "leave") return desk?.drag(null);
        const at = p.position.toLogical(devicePixelRatio);
        if (p.type === "drop") desk?.drop({ x: at.x, y: at.y });
        else desk?.drag({ x: at.x, y: at.y });
      }),
    ];
    // Ce qui était déjà en cours avant que cette page soit prête.
    (async () => {
      snap = await api.snapshot();
      await tick();
      for (const t of await api.transfers()) desk?.update(t);
      const note = await api.note();
      if (note) desk?.receive(note);
    })();
    // Le raccourci habituel pour coller fait la même chose que le bouton.
    const paste = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLInputElement;
      if (typing || e.repeat || e.altKey || e.shiftKey || !(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== "v") return;
      e.preventDefault();
      desk?.paste();
    };
    document.addEventListener("keydown", paste);
    return () => {
      document.removeEventListener("visibilitychange", pause);
      document.removeEventListener("keydown", paste);
      stops.forEach((s) => s.then((stop) => stop()));
    };
  });
</script>

<div class="titlebar" data-tauri-drag-region></div>
<Sky />
{#if snap?.devices.length}
  <Desk bind:this={desk} {snap} {api} />
{:else if snap}
  <Pairing {snap} {api} />
{/if}

<style>
  .titlebar {
    position: absolute;
    inset: 0 0 auto;
    height: 30px;
    z-index: 5;
  }
</style>
