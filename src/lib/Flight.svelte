<script lang="ts">
  // L'écran principal : relie les vrais transferts à la scène.
  import { txt } from "./lang";
  import { onMount, type Snippet } from "svelte";
  import Actors from "./Actors.svelte";
  import type { Stage } from "./stage";
  import { ratio, remaining, speed, title, type Transfer } from "./transfer";

  type Props = {
    /** Ce qui occupe le milieu quand rien ne vole. */
    idle: Snippet<[{ dragging: boolean }]>;
    /** Sous le colis reçu. */
    take: string;
    oncancel: (id: number) => void;
    onreveal: (id: number) => void;
    /** Proposé seulement là où un colis peut être refusé. */
    onrefuse?: () => void;
    /** Un transfert occupe l'écran : on ne change pas d'appareil. */
    onbusy?: (yes: boolean) => void;
    /** Une feuille occupe le milieu : on ne dessine pas la zone dessous. */
    covered?: boolean;
    /** Quelque chose demande une réponse : le dernier colis lui laisse la place. */
    urgent?: boolean;
  };
  let { covered = false, urgent = false, idle, take, oncancel, onreveal, onrefuse, onbusy }: Props = $props();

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
  let droppedAt: { x: number; y: number } | undefined;
  let began = 0;
  /** Vitesse très lissée, pour un temps restant stable. */
  let pace = 0;
  let paced = 0;
  let left = $state(0);
  let fade: ReturnType<typeof setTimeout> | undefined;

  const over = (t: Transfer) => t.phase === "done" || t.phase === "failed";
  const live = $derived(shown !== null && !over(shown));

  $effect(() => onbusy?.(live || waiting.some((t) => !over(t))));

  $effect(() => {
    if (urgent && settled && shown && over(shown)) {
      shown = null;
      opening = false;
      stage?.clear();
    }
  });

  export function drag(on: boolean, at?: { x: number; y: number }) {
    dragging = on;
    if (at) droppedAt = { x: Math.min(330, Math.max(70, at.x)), y: Math.min(330, Math.max(150, at.y)) };
    if (!at && settled) {
      if (on) shown = null;
      opening = false;
      stage?.hover(on);
    }
  }

  /** Ce colis n'est plus à prendre. */
  export function dismiss(id: number) {
    waiting = waiting.filter((w) => w.id !== id);
    if (shown?.id !== id || opening) return;
    shown = null;
    stage?.clear();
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

  const percent = $derived(shown ? Math.floor(ratio(shown) * 100) : 0);
  const status = $derived.by(() => {
    const t = shown;
    if (!t) return "";
    if (t.phase === "failed") return t.error ?? "";
    if (t.phase === "done") {
      if (t.direction === "receive") return take;
      return txt.delivered(t.peer) + (t.skipped ? txt.skipped(t.skipped) : "");
    }
    if (t.phase === "verifying") return txt.verifying;
    if (t.phase === "waiting") return txt.reconnecting;
    if (t.phase === "offered") return txt.tapParcelOn(t.peer);
    if (t.behind) return txt.behind(t.behind);
    if (t.phase !== "active") return txt.preparing;
    return `${txt.percent(percent)} · ${speed(t.speed)}${left > 3 ? ` · ${remaining(left)}` : ""}`;
  });
</script>

<Actors items={shown?.items ?? 1} onlanded={(y) => (landed = y)} {onsettled} ready={(s) => (stage = s)} />

{#if !shown}
  <div class="middle" style:visibility={covered && !dragging ? "hidden" : undefined}>
    {@render idle({ dragging })}
  </div>
{/if}

{#if shown}
  {const t = $derived(shown)}
  <footer>
    {#if landed && t.direction === "receive"}
      <button class={["open", { opening }]} onclick={() => open(t.id)}>
        <span class="hit"></span>
        <strong>{title(t)}</strong>
        <span class="link">{status}</span>
      </button>
      {#if onrefuse && !opening}<button class="pill" onclick={onrefuse}>{txt.refuse}</button>{/if}
    {:else if t.phase === "done" && t.direction === "receive"}
      <strong>{title(t)}</strong>
      <span>{txt.received}</span>
    {:else}
      <strong>{title(t)}</strong>
      <span class="status" role={t.phase === "failed" ? "alert" : undefined}>{status}</span>
      {#if live}
        <div class="bar" role="progressbar" aria-label={txt.progress} aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100">
          <i style="transform: scaleX({ratio(t)})"></i>
        </div>
        {#if t.phase !== "verifying"}
          <button class="pill" onclick={() => oncancel(t.id)}>{txt.cancel}</button>
        {/if}
      {:else if t.phase === "failed" && settled}
        <button class="pill" onclick={() => (shown = null)}>OK</button>
      {/if}
    {/if}
    {#if waiting.length}<small>{txt.waitingCount(waiting.length)}</small>{/if}
  </footer>
{/if}

<style>
  .middle {
    position: absolute;
    inset: 120px 28px 168px;
    max-width: 440px;
    margin: 0 auto;
    animation: appear 0.25s both;
  }

  :global(.low) .middle {
    top: 30px;
    bottom: 160px;
    max-width: 380px;
  }

  @keyframes appear {
    from {
      opacity: 0;
    }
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
    background: var(--track);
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
