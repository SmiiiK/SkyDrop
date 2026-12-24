<script lang="ts">
  // L'animation seule, avec de faux transferts. Absente de l'application.
  import type { api as Api, Device, Shared, Snapshot } from "./lib/api";
  import Desk from "./lib/Desk.svelte";
  import { lang } from "./lib/lang";
  import Pairing from "./lib/Pairing.svelte";
  import Sky from "./lib/Sky.svelte";
  import type { Transfer } from "./lib/transfer";

  let { touch = false }: { touch?: boolean } = $props();

  const en = lang === "en";
  let shared = $state<Shared | null>(null);
  let desk = $state<Desk>();
  let refuse = false;
  let id = 0;
  let current: Transfer | null = null;
  let timer = 0;
  let items = $state(1);

  const device = (id: string, name: string, phone: boolean, online: boolean): Device => ({ id, name, phone, online, refused: false });
  const snap: Snapshot = $state({
    name: "MacBook Pro",
    addresses: ["192.168.1.14"],
    web: ["192.168.1.14:47821"],
    devices: [device("a", en ? "Office PC" : "PC du bureau", false, true), device("b", en ? "Android tablet" : "Tablette Android", false, true), device("c", "iPhone", true, false)],
    selected: "a",
    full: false,
    busy: null,
    pairing: false,
    nearby: [],
    code: null,
  });
  const nothing = async () => {};
  const api = {
    language: async () => lang,
    snapshot: async () => snap,
    transfers: async () => [],
    pair: nothing,
    pairing: async (open: boolean) => void ((snap.pairing = open), (snap.code = open ? "482913" : null)),
    select: async (to: string) => void (snap.selected = to),
    forget: async (gone: string) => {
      snap.devices = snap.devices.filter((d) => d.id !== gone);
      if (snap.selected === gone) snap.selected = snap.devices[0]?.id ?? null;
      if (!snap.devices.length) snap.code = "482913";
      count();
    },
    setAddress: nothing,
    sendDropped: async () => run("send", 4),
    cancel: async () => stop("Envoi annulé."),
    note: async () => null,
    sendClipboard: async () => {
      await new Promise((r) => setTimeout(r, 40));
      if (refuse) throw "L'autre appareil est introuvable sur le réseau.";
    },
    copyNote: nothing,
    dropNote: nothing,
    pick: async () => run("send", 4),
    shared: async () => null,
    sendShared: async () => run("send", 4),
    dropShared: nothing,
    reveal: async () => console.log("Téléchargements s'ouvre"),
  } satisfies typeof Api;

  const count = () => (snap.full = snap.devices.length >= 4);
  // Un vrai glisser depuis le Finder marche aussi.
  function dragging(e: DragEvent, how: "over" | "leave" | "drop") {
    e.preventDefault();
    if (how === "leave") desk?.drag(null);
    else if (how === "over") desk?.drag({ x: e.clientX, y: e.clientY });
    else desk?.drop({ x: e.clientX, y: e.clientY });
  }

  function run(direction: "send" | "receive", seconds: number, fail = false, pause = false) {
    clearInterval(timer);
    const total = seconds * 118e6;
    const label = en ? "Beach holiday.mov" : "Vacances à la mer.mov";
    const t: Transfer = { id: ++id, direction, phase: "active", label, items, done: 0, total, speed: 118e6, error: null, cancelled: false, skipped: 0, peer: snap.devices.find((d) => d.id === snap.selected)?.name ?? "", behind: null };
    snap.busy = snap.selected;
    current = t;
    desk?.update({ ...t });
    let start = performance.now();
    let resumeAt = 0;
    timer = setInterval(() => {
      if (resumeAt) {
        if (performance.now() < resumeAt) return;
        start += 3000;
        resumeAt = 0;
        t.phase = "active";
      }
      const s = (performance.now() - start) / 1000;
      t.done = Math.min(total, s * 118e6);
      t.speed = 118e6 * (1 + Math.sin(s * 2) * 0.06);
      if (pause && t.done > total * 0.5) {
        pause = false;
        resumeAt = performance.now() + 3000;
        t.phase = "waiting";
        return desk?.update({ ...t });
      }
      if (fail && t.done > total * 0.6) return stop(en ? "Connection lost. Nothing incomplete was kept." : "Connexion perdue. Rien d'incomplet n'a été gardé.");
      if (t.done >= total) {
        t.phase = "done";
        snap.busy = null;
        clearInterval(timer);
      }
      desk?.update({ ...t });
    }, 100);
  }

  function stop(error: string) {
    clearInterval(timer);
    snap.busy = null;
    if (current && current.phase === "active") desk?.update({ ...current, phase: "failed", error });
    current = null;
  }

  // Pour les captures : tout se commande depuis la console.
  Object.assign(window, { demo: { snap, run, items: (n: number) => (items = n), share: (s: Shared) => (shared = s), paste: () => desk?.paste(), text: () => desk?.receive({ id: ++id }) } });
</script>

{#if touch}
  <Sky />
  <div class="safe">
    {#if snap.devices.length}<Desk bind:this={desk} {snap} {api} {touch} bind:shared />{:else}<Pairing {snap} {api} />{/if}
  </div>
{:else}
<div class="page">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="window" ondragover={(e) => dragging(e, "over")} ondragleave={(e) => dragging(e, "leave")} ondrop={(e) => dragging(e, "drop")}>
    <Sky />
    {#if snap.devices.length}<Desk bind:this={desk} {snap} {api} />{:else}<Pairing {snap} {api} />{/if}
  </div>
  <nav>
    <button class="pill" draggable="true">Fais-moi glisser sur la fenêtre</button>
    <button class="pill" onclick={() => run("send", 7)}>Envoyer un gros fichier</button>
    <button class="pill" onclick={() => run("send", 0.2)}>Envoyer un petit fichier</button>
    <button class="pill" onclick={() => run("receive", 6)}>Recevoir un gros fichier</button>
    <button class="pill" onclick={() => run("receive", 0.2)}>Recevoir un petit fichier</button>
    <button class="pill" onclick={() => run("send", 24, false, true)}>Coupure puis reprise</button>
    <button class="pill" onclick={() => run("send", 6, true)}>Échec pendant l’envoi</button>
    <button class="pill" onclick={() => run("receive", 6, true)}>Échec à la réception</button>
    <button class="pill" onclick={() => ((refuse = false), desk?.paste())}>Envoyer un texte</button>
    <button class="pill" onclick={() => desk?.receive({ id: ++id })}>Recevoir un texte</button>
    <button class="pill" onclick={() => ((refuse = true), desk?.paste())}>Texte qui ne part pas</button>
    <label><input type="number" min="1" max="120" bind:value={items} /> fichier(s) dans le colis</label>
    {#each snap.devices as d (d.id)}<label><input type="checkbox" bind:checked={d.online} /> {d.name} connecté</label>{/each}
    <button class="pill" disabled={snap.full} onclick={() => (snap.devices.push(device(String(++id), `Appareil ${id}`, false, true)), count())}>Ajouter un appareil</button>
  </nav>
</div>
{/if}

<style>
  .page {
    height: 100%;
    display: flex;
    flex-wrap: wrap;
    gap: 28px;
    align-items: center;
    align-content: center;
    justify-content: center;
    overflow: auto;
    background: color-mix(in srgb, var(--sky-mid) 60%, var(--hill-far));
  }

  .window {
    position: relative;
    width: 400px;
    height: 540px;
    border-radius: 14px;
    overflow: hidden;
    box-shadow: 0 18px 50px rgb(10 25 50 / 0.3);
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 9px;
    align-items: flex-start;
  }

  input[type="number"] {
    width: 60px;
  }
</style>
