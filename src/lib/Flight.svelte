<script lang="ts">
  // L'écran principal : relie les vrais transferts à la scène.
  import { onMount } from "svelte";
  import Actors from "./Actors.svelte";
  import { ratio, remaining, speed, type Snapshot, type Transfer } from "./api";
  import type { Stage } from "./stage";

  type Props = {
    peer: NonNullable<Snapshot["peer"]>;
    oncancel: (id: number) => void;
    onreveal: (id: number) => void;
    onforget: () => void;
    onaddress: (address: string) => Promise<void>;
    /** Une feuille occupe le milieu : on ne dessine pas la zone dessous. */
    covered?: boolean;
  };
  let { covered = false, peer, oncancel, onreveal, onforget, onaddress }: Props = $props();

  /** Un fichier envoyé plus vite que ça a droit à la version courte. */
  const SHORT = 1500;

  let stage: Stage | undefined;
  let shown = $state<Transfer | null>(null);
  let waiting = $state<Transfer[]>([]);
  let dragging = $state(false);
  let landed = $state(false);
  let settled = $state(true);
  /** Le colis reçu est en train de s'ouvrir. */
  let opening = $state(false);
  let askAddress = $state(false);
  let address = $state("");
  let addressError = $state("");
  let droppedAt: { x: number; y: number } | undefined;
  let began = 0;
  /** Vitesse très lissée, pour un temps restant stable. */
  let pace = 0;
  let paced = 0;
  let left = $state(0);
  let fade: ReturnType<typeof setTimeout> | undefined;

  const over = (t: Transfer) => t.phase === "done" || t.phase === "failed";
  const live = $derived(shown !== null && !over(shown));

  export function drag(on: boolean, at?: { x: number; y: number }) {
    dragging = on;
    if (at) droppedAt = { x: Math.min(330, Math.max(70, at.x)), y: Math.min(330, Math.max(150, at.y)) };
    if (!at && settled) {
      if (on && shown) shown = null;
      opening = false;
      stage?.hover(on);
    }
  }

  export function update(t: Transfer) {
    if (shown?.id === t.id) {
      shown = t;
      follow(t);
    } else if (settled && !live) {
      start(t);
    } else {
      const i = waiting.findIndex((w) => w.id === t.id);
      if (i < 0) waiting.push(t);
      else waiting[i] = t;
    }
  }

  function start(t: Transfer) {
    clearTimeout(fade);
    shown = t;
    settled = false;
    landed = false;
    opening = false;
    began = performance.now();
    pace = paced = left = 0;
    stage?.begin(t.direction, t.direction === "send" ? droppedAt : undefined);
    droppedAt = undefined;
    follow(t);
  }

  function follow(t: Transfer) {
    stage?.progress(ratio(t));
    estimate(t);
    if (over(t)) stage?.finish(t.phase === "done", performance.now() - began < SHORT);
  }

  function estimate(t: Transfer) {
    const now = performance.now();
    if (t.phase !== "active" || t.speed <= 0) {
      pace = paced = left = 0;
      return;
    }
    const dt = paced ? (now - paced) / 1000 : 0;
    pace = pace ? pace + (t.speed - pace) * (1 - Math.exp(-dt / 5)) : t.speed;
    paced = now;
    const seconds = (t.total - t.done) / pace;
    // Inutile pour ce qui sera fini avant d'avoir été lu.
    if (left || (now - began > 1500 && seconds > 8)) left = seconds;
  }

  /** Le colis s'ouvre, le dossier apparaît, puis on peut de nouveau envoyer. */
  function open(id: number) {
    if (opening) return;
    opening = true;
    const wait = stage?.unpack(() => {
      if (!opening) return;
      opening = false;
      shown = null;
    });
    setTimeout(() => onreveal(id), wait ?? 0);
  }

  function onsettled() {
    settled = true;
    // Reçus pendant que la fenêtre était cachée : on ne rejoue que le dernier.
    const last = waiting.findLastIndex(over);
    waiting = waiting.filter((w, i) => !over(w) || i === last);
    // Un transfert qui bouge passe avant ceux qui patientent encore.
    const i = Math.max(0, waiting.findIndex((w) => w.phase !== "queued"));
    const [next] = waiting.splice(i, 1);
    if (next) return start(next);
    if (shown?.direction === "send" && shown.phase === "done") {
      fade = setTimeout(() => (shown = null), 5000);
    }
  }

  onMount(() => () => clearTimeout(fade));

  async function saveAddress(e: Event) {
    e.preventDefault();
    addressError = "";
    try {
      await onaddress(address);
      askAddress = false;
    } catch (err) {
      addressError = String(err);
    }
  }

  const percent = $derived(shown ? Math.floor(ratio(shown) * 100) : 0);
  const status = $derived.by(() => {
    const t = shown;
    if (!t) return "";
    if (t.phase === "failed") return t.error ?? "";
    if (t.phase === "done") {
      if (t.direction === "receive") return "Voir dans Téléchargements";
      const note = t.skipped ? ` (${t.skipped} raccourci${t.skipped > 1 ? "s" : ""} ignoré${t.skipped > 1 ? "s" : ""})` : "";
      return `Bien arrivé sur ${peer.name}${note}`;
    }
    if (t.phase === "verifying") return "Vérification…";
    if (t.phase === "waiting") return "Connexion perdue, reprise dès que possible";
    if (t.phase !== "active") return "Préparation…";
    return `${percent} % · ${speed(t.speed)}${left > 3 ? ` · ${remaining(left)}` : ""}`;
  });
</script>

<header>
  <h1><span class={["dot", { online: peer.online }]}></span>{peer.name}</h1>
  <p>{peer.online ? "Connecté" : peer.refused ? "Liaison perdue" : "Hors ligne"}</p>
</header>

<Actors items={shown?.items ?? 1} onlanded={(y) => (landed = y)} {onsettled} ready={(s) => (stage = s)} />

{#if !shown}
  <div class={["zone", { dragging }]} style:visibility={covered && !dragging ? "hidden" : undefined}>
    {#if peer.refused}
      <strong>{peer.name} ne reconnaît plus cet ordinateur</strong>
      <button class="pill" onclick={onforget}>Relier à nouveau</button>
    {:else if peer.online || dragging}
      <strong>{dragging ? "Lâche, ça part !" : "Glisse tes fichiers ici"}</strong>
      <span>{dragging ? "" : "Fichiers et dossiers partent aussitôt"}</span>
    {:else}
      <strong>En attente de {peer.name}</strong>
      {#if askAddress}
        <form onsubmit={saveAddress}>
          <!-- svelte-ignore a11y_autofocus -->
          <input bind:value={address} placeholder="192.168.1.20" aria-label="Adresse IP de {peer.name}" autofocus />
          <button class="pill">OK</button>
        </form>
        {#if addressError}<span role="alert">{addressError}</span>{/if}
      {:else}
        <span>Ouvre SkyDrop sur cet ordinateur</span>
        <button class="link" onclick={() => (askAddress = true)}>Saisir son adresse IP</button>
      {/if}
    {/if}
  </div>
{/if}

{#if shown}
  {const t = $derived(shown)}
  <footer>
    {#if landed && t.direction === "receive"}
      <button class={["open", { opening }]} onclick={() => open(t.id)}>
        <span class="hit"></span>
        <strong>{t.label}</strong>
        <span class="link">{status}</span>
      </button>
    {:else if t.phase === "done" && t.direction === "receive"}
      <strong>{t.label}</strong>
      <span>Reçu et vérifié</span>
    {:else}
      <strong>{t.label}</strong>
      <span class="status" role={t.phase === "failed" ? "alert" : undefined}>{status}</span>
      {#if live}
        <div class="bar" role="progressbar" aria-label="Progression" aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100">
          <i style="transform: scaleX({ratio(t)})"></i>
        </div>
        {#if t.phase !== "verifying"}
          <button class="pill" onclick={() => oncancel(t.id)}>Annuler</button>
        {/if}
      {:else if t.phase === "failed" && settled}
        <button class="pill" onclick={() => (shown = null)}>OK</button>
      {/if}
    {/if}
    {#if waiting.length}<small>+ {waiting.length} en attente</small>{/if}
  </footer>
{/if}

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

  p {
    margin: 0;
    font-size: 13px;
    color: var(--ink-soft);
  }

  .dot {
    flex: none;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--offline);
    transition: background 0.3s;
  }

  .dot.online {
    background: var(--online);
    box-shadow: 0 0 0 4px color-mix(in srgb, var(--online) 25%, transparent);
  }

  .zone {
    position: absolute;
    inset: 120px 28px 168px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    text-align: center;
    border: 2px dashed color-mix(in srgb, var(--ink) 28%, transparent);
    border-radius: 28px;
    animation: appear 0.25s both;
    transition:
      border-color 0.2s,
      background 0.2s;
  }

  @keyframes appear {
    from {
      opacity: 0;
    }
  }

  .zone.dragging {
    justify-content: flex-end;
    padding-bottom: 26px;
    border-color: var(--accent);
    background: color-mix(in srgb, var(--card) 45%, transparent);
  }

  .zone strong {
    font-size: 17px;
  }

  .zone span {
    color: var(--ink-soft);
  }

  .zone .pill,
  .zone .link {
    margin-top: 8px;
  }

  form {
    display: flex;
    gap: 8px;
    align-items: baseline;
  }

  input {
    width: 150px;
    padding: 7px 12px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: var(--card);
    user-select: text;
    -webkit-user-select: text;
  }

  footer {
    position: absolute;
    inset: auto 24px 0;
    height: 116px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    text-align: center;
    color: var(--on-hill);
  }

  footer strong {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 15px;
  }

  .status {
    font-variant-numeric: tabular-nums;
  }

  footer .pill {
    margin-top: 7px;
  }

  footer small {
    position: absolute;
    left: 0;
    bottom: 10px;
  }

  .bar {
    width: 190px;
    height: 5px;
    margin-top: 4px;
    border-radius: 9px;
    overflow: hidden;
    background: color-mix(in srgb, var(--on-hill) 18%, transparent);
  }

  .bar i {
    display: block;
    height: 100%;
    background: var(--on-hill);
    transform-origin: left;
    transition: transform 0.12s linear;
  }

  .open {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    max-width: 100%;
    transition: opacity 0.25s;
  }

  .open.opening {
    opacity: 0;
    pointer-events: none;
  }

  /* Agrandit la zone cliquable jusqu'au colis posé au-dessus. */
  .hit {
    position: absolute;
    left: 50%;
    bottom: 0;
    width: 120px;
    height: 105px;
    transform: translateX(-50%);
  }
</style>
