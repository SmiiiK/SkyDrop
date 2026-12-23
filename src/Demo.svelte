<script lang="ts">
  // L'animation seule, avec de faux transferts. Absente de l'application.
  import type { Transfer } from "./lib/api";
  import Flight from "./lib/Flight.svelte";
  import Sky from "./lib/Sky.svelte";

  let flight: Flight;
  let id = 0;
  let current: Transfer | null = null;
  let timer = 0;
  let items = $state(1);
  let online = $state(true);

  function run(direction: "send" | "receive", seconds: number, fail = false) {
    clearInterval(timer);
    const total = seconds * 118e6;
    const label = items > 1 ? `${items} éléments` : "Vacances à la mer.mov";
    const t: Transfer = { id: ++id, direction, phase: "active", label, items, done: 0, total, speed: 118e6, error: null, cancelled: false, skipped: 0 };
    current = t;
    if (direction === "send") flight.drag(false, { x: 210, y: 250 });
    flight.update({ ...t });
    const start = performance.now();
    timer = setInterval(() => {
      const s = (performance.now() - start) / 1000;
      t.done = Math.min(total, s * 118e6);
      t.speed = 118e6 * (1 + Math.sin(s * 2) * 0.06);
      if (fail && t.done > total * 0.6) return stop("Connexion perdue. Rien d'incomplet n'a été gardé.");
      if (t.done >= total) {
        t.phase = "done";
        clearInterval(timer);
      }
      flight.update({ ...t });
    }, 100);
  }

  function stop(error: string) {
    clearInterval(timer);
    if (current && current.phase === "active") flight.update({ ...current, phase: "failed", error });
    current = null;
  }
</script>

<div class="page">
  <div class="window">
    <Sky />
    <Flight
      bind:this={flight}
      peer={{ name: "PC du bureau", online, refused: false }}
      oncancel={() => stop("Envoi annulé.")}
      onreveal={() => alert("Ouvrirait Téléchargements, avec le fichier sélectionné.")}
      onforget={() => {}}
      onaddress={async () => {}}
    />
  </div>
  <nav>
    <button class="pill" onpointerenter={() => flight.drag(true)} onpointerleave={() => flight.drag(false)}>Survole-moi (fichier au-dessus)</button>
    <button class="pill" onclick={() => run("send", 7)}>Envoyer un gros fichier</button>
    <button class="pill" onclick={() => run("send", 0.2)}>Envoyer un petit fichier</button>
    <button class="pill" onclick={() => run("receive", 6)}>Recevoir un gros fichier</button>
    <button class="pill" onclick={() => run("receive", 0.2)}>Recevoir un petit fichier</button>
    <button class="pill" onclick={() => run("send", 6, true)}>Coupure pendant l’envoi</button>
    <button class="pill" onclick={() => run("receive", 6, true)}>Coupure à la réception</button>
    <label><input type="number" min="1" max="120" bind:value={items} /> fichier(s) dans le colis</label>
    <label><input type="checkbox" bind:checked={online} /> connecté</label>
  </nav>
</div>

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
