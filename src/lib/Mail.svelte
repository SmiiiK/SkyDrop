<script lang="ts">
  // Coller du texte ici, le copier là-bas.
  import { txt } from "./lang";
  import { onMount } from "svelte";
  import type { Note } from "./transfer";
  import { CARD, Paper, type PaperParts } from "./paper";

  type Props = {
    online: boolean;
    /** Envoie le contenu du presse-papiers. */
    onsend: () => Promise<void>;
    oncopy: (id: number) => Promise<void>;
    ondiscard: (id: number) => void;
    /** Vrai quand la feuille occupe le milieu de la fenêtre. */
    onshown: (yes: boolean) => void;
  };
  let { online, onsend, oncopy, ondiscard, onshown }: Props = $props();

  const DOTS = 14;
  const parts: Partial<PaperParts> & { faces: SVGPathElement[]; dots: SVGCircleElement[] } = $state.raw({ faces: [], dots: [] });
  let paper: Paper | undefined;

  let note = $state<Note | null>(null);
  let card = $state<"hidden" | "open" | "copied" | "leaving" | "dropped">("hidden");
  let width = $state(400);
  /** Ce que l'écran a de plus que la scène, de chaque côté. */
  const margin = $derived(Math.max(0, (width - 400) / 2));
  let sending = $state(false);
  let message = $state<{ text: string; error: boolean } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let closing: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    const calm = matchMedia("(prefers-reduced-motion: reduce)");
    paper = new Paper(parts as PaperParts, () => calm.matches);
    return () => {
      paper?.destroy();
      clearTimeout(timer);
      clearTimeout(closing);
    };
  });

  export function receive(n: Note) {
    if (note?.id === n.id) return;
    clearTimeout(closing);
    note = n;
    card = "hidden";
    onshown(true);
    paper?.receive(() => {
      if (note?.id === n.id) card = "open";
    });
  }

  export async function send() {
    if (sending || !online) return;
    sending = true;
    say(null);
    let why = "";
    const flown = new Promise<void>((resolve) => paper?.send(() => resolve()));
    try {
      await onsend();
      paper?.sent(true);
    } catch (e) {
      why = String(e);
      paper?.sent(false);
    }
    await flown;
    sending = false;
    say(why || txt.textSent, why !== "");
  }

  function say(text: string | null, error = false) {
    clearTimeout(timer);
    message = text === null ? null : { text, error };
    if (text !== null) timer = setTimeout(() => (message = null), error ? 5000 : 2200);
  }

  async function copy() {
    if (!note || card !== "open") return;
    const { id } = note;
    try {
      await oncopy(id);
    } catch (e) {
      return say(String(e), true);
    }
    if (note?.id !== id) return;
    card = "copied";
    closing = setTimeout(() => leave(), 1000);
  }

  function discard() {
    if (!note || card !== "open") return;
    ondiscard(note.id);
    leave("dropped");
  }

  function leave(how: "leaving" | "dropped" = "leaving") {
    card = how;
    closing = setTimeout(() => {
      card = "hidden";
      note = null;
      onshown(false);
    }, 320);
  }
</script>

<div class="scene" bind:clientWidth={width}>
<svg class="air" viewBox="0 0 400 540" aria-hidden="true">
  <path bind:this={parts.out} d="M286 420C250 470 150 470 96 400C40 322 96 236 164 262C232 290 172 372 118 330C70 292 150 190 250 176C330 164 390 130 {450 + margin} 60" fill="none" />
  <path bind:this={parts.in} d="M{-50 - margin} 96C40 40 220 60 300 128C368 190 316 268 246 238C190 212 236 140 292 178C330 208 290 290 200 262C190 258 190 250 200 240" fill="none" />
  {#each { length: DOTS } as _, i (i)}
    <circle bind:this={parts.dots[i]} class="dot" r={2.3 - i * 0.08} />
  {/each}
  <path bind:this={parts.shadow} class="shadow" />
  <g bind:this={parts.root} class="paper">
    <path bind:this={parts.faces[0]} class="left" />
    <path bind:this={parts.faces[1]} class="right" />
    <g bind:this={parts.lines} class="lines">
      <path d="M-11 -11H11M-11 -4H11M-11 3H11M-11 10H3" />
    </g>
    <path bind:this={parts.faces[2]} class="flap-left" />
    <path bind:this={parts.faces[3]} class="flap-right" />
  </g>
</svg>

{#if note && card !== "hidden"}
  <div class={["card", card]} style="left:calc(50% + {CARD.x - 200}px);top:{CARD.y}px;width:{CARD.w}px;height:{CARD.h}px">
    <button class="text" onclick={copy} aria-label={txt.copyReceived}>
      <span class="title">{txt.textReceived}</span>
      <!-- Toujours les mêmes traits : le vrai texte peut être un mot de passe. -->
      <svg class="hidden-text" viewBox="0 0 216 48" aria-hidden="true"><path d="M3 6H205M3 24H180M3 42H112" /></svg>
      <span class="action">
        {#if card === "open" || card === "dropped"}
          <svg viewBox="0 0 20 20" aria-hidden="true"><rect x="7" y="6.500" width="9.500" height="11" rx="2.500" /><path d="M13 3.500H6A2.500 2.500 0 0 0 3.500 6V13.500" /></svg>
          {txt.copy}
        {:else}
          <svg class="tick" viewBox="0 0 20 20" aria-hidden="true"><path d="M4 10.500L8.300 15L16.500 5.500" /></svg>
          {txt.copied}
        {/if}
      </span>
    </button>
    {#if card === "open"}
      <button class="close" onclick={discard} aria-label={txt.discard}>
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M6 6L14 14M14 6L6 14" /></svg>
      </button>
    {/if}
  </div>
{/if}

</div>

{#if online || message}
  <div class="corner">
    <span class={["tip", { shown: message, error: message?.error }]} role="status">{message?.text ?? txt.pasteText}</span>
    <button class={["send", { sending }]} onclick={send} disabled={!online} aria-label={txt.pasteAndSend}>
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M6 3.500H14.500L18.500 7.500V20.500H6Z" />
        <path d="M14.500 3.500V7.500H18.500M9 11.500H15.500M9 15H13.500" />
      </svg>
    </button>
  </div>
{/if}

<style>
  svg {
    fill: none;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  /* Même repère que l'avion, posé en bas d'un écran parfois plus haut. */
  .scene {
    position: absolute;
    inset: auto 0 0;
    height: 540px;
    z-index: 2;
    pointer-events: none;
  }

  .card {
    pointer-events: auto;
  }

  .air {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
    pointer-events: none;
    z-index: 2;
  }

  .dot {
    fill: var(--trail);
    opacity: 0;
  }

  .shadow {
    filter: blur(3px);
    fill: #17304a;
    opacity: 0;
  }

  .paper {
    opacity: 0;
    --fold: 0;
  }

  .paper path {
    stroke-width: 0.6;
  }

  .left {
    fill: var(--paper);
    stroke: var(--paper);
  }

  .right {
    fill: color-mix(in srgb, var(--paper-shade) calc(var(--fold) * 100%), var(--paper));
    stroke: color-mix(in srgb, var(--paper-shade) calc(var(--fold) * 100%), var(--paper));
  }

  .flap-left {
    fill: color-mix(in srgb, var(--paper-fold) calc(var(--fold) * 100%), var(--paper));
  }

  .flap-right {
    fill: color-mix(in srgb, var(--paper-deep) calc(var(--fold) * 100%), var(--paper));
  }

  @supports not (color: color-mix(in srgb, red, red)) {
    .right {
      fill: var(--paper-shade);
      stroke: var(--paper-shade);
    }

    .flap-left {
      fill: var(--paper-fold);
    }

    .flap-right {
      fill: var(--paper-deep);
    }
  }

  .paper .lines path {
    stroke: var(--paper-ink);
    stroke-width: 2;
    opacity: 0.4;
  }

  .card {
    position: absolute;
    z-index: 3;
    transform: translate(-50%, -50%);
    border-radius: 3px;
    background: var(--paper);
    color: var(--paper-text);
    box-shadow:
      0 1px 2px rgb(15 35 60 / 0.14),
      0 12px 28px rgb(15 35 60 / 0.2);
    transition:
      transform 0.3s cubic-bezier(0.5, 0, 0.8, 0.4),
      opacity 0.3s;
  }

  /* Les plis de l'avion restent marqués dans la feuille. */
  .card::before {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    pointer-events: none;
    background:
      linear-gradient(90deg, transparent calc(50% - 1px), rgb(90 120 150 / 0.13) 50%, transparent calc(50% + 1.500px)),
      linear-gradient(to bottom right, transparent calc(50% - 1px), rgb(90 120 150 / 0.1) 50%, transparent calc(50% + 1.500px)) 0 0 / 50% 81% no-repeat,
      linear-gradient(to bottom left, transparent calc(50% - 1px), rgb(90 120 150 / 0.1) 50%, transparent calc(50% + 1.500px)) 100% 0 / 50% 81% no-repeat;
  }

  .card.leaving {
    opacity: 0;
    transform: translate(-50%, -78%) scale(0.92);
  }

  /* Jetée : elle tombe, au lieu de s'envoler comme une feuille copiée. */
  .card.dropped {
    opacity: 0;
    transform: translate(-50%, -26%) rotate(5deg) scale(0.86);
  }

  .card.leaving,
  .card.dropped {
    pointer-events: none;
  }

  .text {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 16px 18px 12px;
    text-align: left;
    animation: appear 0.25s both;
  }

  .title {
    font-size: 15px;
    font-weight: 700;
  }

  .hidden-text {
    width: 100%;
    height: 48px;
    stroke: var(--paper-ink);
    stroke-width: 5;
    opacity: 0.28;
  }

  .action {
    align-self: center;
    display: flex;
    align-items: center;
    gap: 6px;
    font-weight: 700;
    color: var(--paper-accent);
  }

  .action svg,
  .close svg {
    width: 17px;
    height: 17px;
    stroke: currentColor;
    stroke-width: 1.8;
  }

  .copied .action,
  .leaving .action {
    color: var(--paper-ok);
  }

  .tick {
    stroke-width: 2.6 !important;
    stroke-dasharray: 20;
    animation: tick 0.3s ease-out both;
  }

  .close {
    position: absolute;
    z-index: 1;
    top: 0;
    right: 0;
    width: 40px;
    height: 40px;
    display: grid;
    place-items: center;
    color: var(--paper-ink);
  }

  .corner {
    position: absolute;
    z-index: 3;
    /* Là d'où part l'avion en papier, même si l'écran est plus large. */
    right: max(20px, calc(50% - 180px));
    bottom: 20px;
    display: flex;
    align-items: center;
    gap: 8px;
    pointer-events: none;
  }

  .send {
    flex: none;
    width: 44px;
    height: 44px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--card);
    color: var(--ink);
    box-shadow: inset 0 0 0 1px var(--line);
    pointer-events: auto;
    transition:
      transform 0.15s,
      opacity 0.2s;
  }

  .send:hover {
    transform: translateY(-2px);
  }

  .send:active {
    transform: scale(0.94);
  }

  .send:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .send:focus-visible {
    border-radius: 50%;
  }

  .send svg {
    width: 23px;
    height: 23px;
    stroke: currentColor;
    stroke-width: 1.7;
    transition: opacity 0.2s;
  }

  /* La feuille n'est plus sur le bouton : elle vole. */
  .sending svg {
    opacity: 0.25;
  }

  .tip {
    max-width: 230px;
    padding: 5px 11px;
    border-radius: 12px;
    background: var(--card);
    color: var(--ink);
    font-size: 13px;
    font-weight: 600;
    opacity: 0;
    transform: translateX(6px);
    transition:
      opacity 0.15s,
      transform 0.15s;
  }

  .tip.shown,
  .corner:has(.send:hover) .tip,
  .corner:has(.send:focus-visible) .tip {
    opacity: 1;
    transform: none;
  }

  /* Plus précis que les règles de survol ci-dessus. */
  .corner:has(.send.sending) .tip:not(.shown) {
    opacity: 0;
  }

  @keyframes appear {
    from {
      opacity: 0;
    }
  }

  @keyframes tick {
    from {
      stroke-dashoffset: 20;
    }
    to {
      stroke-dashoffset: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .card,
    .tip,
    .send {
      transition: opacity 0.2s;
    }
    .card.leaving,
    .card.dropped {
      transform: translate(-50%, -50%);
    }
  }
</style>
