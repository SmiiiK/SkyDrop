<script lang="ts">
  // L'animation seule, avec de faux transferts. Absente de l'application.
  import type { Transfer } from "./lib/api";
  import Flight from "./lib/Flight.svelte";
  import Mail from "./lib/Mail.svelte";
  import Sky from "./lib/Sky.svelte";

  let flight: Flight;
  let mail: Mail;
  let covered = $state(false);
  let refuse = false;
  let id = 0;
  let current: Transfer | null = null;
  let timer = 0;
  let items = $state(1);
  let online = $state(true);

  function run(direction: "send" | "receive", seconds: number, fail = false, pause = false) {
    clearInterval(timer);
    const total = seconds * 118e6;
    const label = items > 1 ? `${items} éléments` : "Vacances à la mer.mov";
    const t: Transfer = { id: ++id, direction, phase: "active", label, items, done: 0, total, speed: 118e6, error: null, cancelled: false, skipped: 0 };
    current = t;
    if (direction === "send") flight.drag(false, { x: 210, y: 250 });
    flight.update({ ...t });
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
        return flight.update({ ...t });
      }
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
      {covered}
    />
    <Mail
      bind:this={mail}
      {online}
      onsend={async () => {
        await new Promise((r) => setTimeout(r, 40));
        if (refuse) throw "L'autre ordinateur est introuvable sur le réseau.";
      }}
      oncopy={async () => {}}
      ondiscard={() => {}}
      onshown={(yes) => (covered = yes)}
    />
  </div>
  <nav>
    <button class="pill" onpointerenter={() => flight.drag(true)} onpointerleave={() => flight.drag(false)}>Survole-moi (fichier au-dessus)</button>
    <button class="pill" onclick={() => run("send", 7)}>Envoyer un gros fichier</button>
    <button class="pill" onclick={() => run("send", 0.2)}>Envoyer un petit fichier</button>
    <button class="pill" onclick={() => run("receive", 6)}>Recevoir un gros fichier</button>
    <button class="pill" onclick={() => run("receive", 0.2)}>Recevoir un petit fichier</button>
    <button class="pill" onclick={() => run("send", 24, false, true)}>Coupure puis reprise</button>
    <button class="pill" onclick={() => run("send", 6, true)}>Échec pendant l’envoi</button>
    <button class="pill" onclick={() => run("receive", 6, true)}>Échec à la réception</button>
    <button class="pill" onclick={() => ((refuse = false), mail.send())}>Envoyer un texte</button>
    <button class="pill" onclick={() => mail.receive({ id: ++id, preview: "Rendez-vous samedi à 10 h devant la gare.\nhttps://exemple.fr/itineraire" })}>Recevoir un texte</button>
    <button class="pill" onclick={() => ((refuse = true), mail.send())}>Texte qui ne part pas</button>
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
