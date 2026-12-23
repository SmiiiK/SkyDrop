<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { onMount, tick } from "svelte";
  import { api, type Note, type Snapshot, type Transfer } from "./lib/api";
  import Flight from "./lib/Flight.svelte";
  import Mail from "./lib/Mail.svelte";
  import Pairing from "./lib/Pairing.svelte";
  import Sky from "./lib/Sky.svelte";

  let snap = $state<Snapshot | null>(null);
  let flight = $state<Flight>();
  let mail = $state<Mail>();
  let covered = $state(false);

  onMount(() => {
    const pause = () => document.documentElement.classList.toggle("paused", document.hidden);
    document.addEventListener("visibilitychange", pause);
    const stops = [
      listen<Snapshot>("state", (e) => (snap = e.payload)),
      listen<Transfer>("transfer", (e) => flight?.update(e.payload)),
      listen<Note>("note", (e) => mail?.receive(e.payload)),
      // Le dépôt lui-même est traité en Rust ; ici on ne fait que l'illustrer.
      getCurrentWebview().onDragDropEvent(({ payload: p }) => {
        if (p.type === "enter") flight?.drag(true);
        else if (p.type === "leave") flight?.drag(false);
        else if (p.type === "drop") {
          const at = p.position.toLogical(devicePixelRatio);
          flight?.drag(false, { x: at.x, y: at.y });
        }
      }),
    ];
    // Ce qui était déjà en cours avant que cette page soit prête.
    (async () => {
      snap = await api.snapshot();
      await tick();
      for (const t of await api.transfers()) flight?.update(t);
      const note = await api.note();
      if (note) mail?.receive(note);
    })();
    // Le raccourci habituel pour coller fait la même chose que le bouton.
    const paste = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLInputElement;
      if (typing || e.repeat || e.altKey || e.shiftKey || !(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== "v") return;
      e.preventDefault();
      mail?.send();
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
{#if snap?.peer}
  <Flight
    bind:this={flight}
    peer={snap.peer}
    oncancel={api.cancel}
    onreveal={api.reveal}
    onforget={api.forget}
    onaddress={api.setAddress}
    {covered}
  />
  <Mail
    bind:this={mail}
    online={snap.peer.online}
    onsend={api.sendClipboard}
    oncopy={api.copyNote}
    ondiscard={api.dropNote}
    onshown={(yes) => (covered = yes)}
  />
{:else if snap}
  <Pairing state={snap} />
{/if}

<style>
  .titlebar {
    position: absolute;
    inset: 0 0 auto;
    height: 30px;
    z-index: 5;
  }
</style>
