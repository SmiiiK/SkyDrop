<script lang="ts">
  import { onMount } from "svelte";
  import { HEIGHT, Stage, WIDTH } from "./stage";

  type Props = {
    items: number;
    onlanded: (yes: boolean) => void;
    onsettled: () => void;
    ready: (stage: Stage) => void;
  };
  let { items, onlanded, onsettled, ready }: Props = $props();

  let air: SVGSVGElement;
  let plane: SVGGElement, body: SVGGElement, rope: SVGLineElement, parcel: SVGGElement;
  let chute: SVGGElement, route: SVGPathElement, trail: SVGPathElement;
  let inside: SVGGElement, flaps: SVGGElement, sheets: SVGGElement, sparks: SVGGElement;

  onMount(() => {
    const calm = matchMedia("(prefers-reduced-motion: reduce)");
    const stage = new Stage(
      { air, plane, body, rope, parcel, chute, route, trail, inside, flaps, sheets, sparks },
      () => calm.matches,
      (yes) => onlanded(yes),
      () => onsettled(),
    );
    ready(stage);
    return () => stage.destroy();
  });
</script>

<svg bind:this={air} viewBox="0 0 {WIDTH} {HEIGHT}" aria-hidden="true">
  <path bind:this={route} class="route" />
  <path bind:this={trail} class="route" />

  <line bind:this={rope} stroke="var(--rope)" stroke-width="1.8" stroke-linecap="round" />

  <g bind:this={parcel} style="opacity: 0">
    <g bind:this={chute} style="opacity: 0">
      <g fill="none" stroke="var(--rope)" stroke-width="1.4" stroke-linecap="round">
        <path d="M-43 -58L-9 -19M-15 -61L-4 -19M15 -61L4 -19M43 -58L9 -19" />
      </g>
      <path
        d="M-45 -57C-45 -86 -24 -103 0 -103S45 -86 45 -57Q37.500 -65 30 -60Q22.500 -66 15 -60Q7.500 -66 0 -60Q-7.500 -66 -15 -60Q-22.500 -66 -30 -60Q-37.500 -65 -45 -57Z"
        fill="#ff7f62"
      />
      <path d="M-15 -60C-15 -83 -8 -100 0 -103C8 -100 15 -83 15 -60Q7.500 -66 0 -60Q-7.500 -66 -15 -60Z" fill="#fff4e6" />
      <path d="M-45 -57C-45 -86 -24 -103 0 -103C-19 -99 -30 -82 -30 -60Q-37.500 -65 -45 -57Z" fill="#fff4e6" />
      <path d="M45 -57C45 -86 24 -103 0 -103C19 -99 30 -82 30 -60Q37.500 -65 45 -57Z" fill="#fff4e6" />
    </g>
    <g bind:this={sparks} style="opacity: 0">
      {#each ["#ff7f62", "#ffd27a", "#7cc4ee", "#fff4e6", "#ff7f62", "#7cc4ee", "#ffd27a"] as color, i (i)}
        <circle r={i % 2 ? 3.4 : 2.6} fill={color} />
      {/each}
    </g>
    <!-- Ouvert : l'intérieur du carton, les fichiers, puis la face avant par-dessus. -->
    <g bind:this={inside} style="opacity: 0">
      <path d="M-22 -10V-17Q-22 -21 -18 -21H18Q22 -21 22 -17V-10Z" fill="#9a622f" />
    </g>
    <g bind:this={sheets} style="opacity: 0">
      {#each { length: items > 1 ? 3 : 1 } as _, i (i)}
        <g>
          <path d="M-10 -15H4L11 -8V12Q11 15 8 15H-8Q-11 15 -11 12V-14Q-11 -15 -10 -15Z" fill="#fffdf9" stroke="#c9d6e4" stroke-width="0.8" />
          <path d="M4 -15V-10Q4 -8 6 -8H11Z" fill="#c9d6e4" />
          <path d="M-6 -3H6M-6 2.500H6M-6 8H2" stroke="#9db3c9" stroke-width="1.800" stroke-linecap="round" />
        </g>
      {/each}
    </g>
    <rect x="-23" y="-20" width="46" height="40" rx="8" fill="#e2a86c" />
    <path d="M-23 8v4a8 8 0 0 0 8 8h30a8 8 0 0 0 8 -8v-4z" fill="#cf9155" />
    <rect x="-5" y="-20" width="10" height="40" fill="#f8dcb2" />
    {#if items > 1}
      <rect x="-15" y="-11" width="30" height="21" rx="7" fill="#fffaf2" />
      <text y="5" text-anchor="middle" font-size="15" font-weight="700" fill="#7a4a22">{items > 99 ? "99+" : items}</text>
    {/if}
    <g bind:this={flaps} style="opacity: 0">
      <rect y="-3" width="21" height="6" rx="2.500" fill="#d29a5e" />
      <rect y="-3" width="21" height="6" rx="2.500" fill="#d29a5e" />
    </g>
  </g>

  <g bind:this={plane}>
    <g bind:this={body}>
      <path d="M-44 -5C-54 -14 -58 -27 -53 -31C-44 -32 -35 -22 -28 -13Z" fill="#ff7f62" />
      <path d="M-49 -4C-42 -15 -12 -20 14 -19C36 -18 51 -9 51 2S35 17 12 17C-16 17 -40 9 -49 -4Z" fill="#fff8ee" />
      <path d="M-43 2C-20 9 20 10 50.500 4C48 13 32 17 12 17C-12 17 -32 11 -43 2Z" fill="#ffd9c4" />
      <path d="M17 -18.800C31 -17 41 -11 45 -4C38 -2 29 -2 22 -3C17 -4 15 -8 15 -12Z" fill="#7cc4ee" />
      <circle cx="2" cy="-6" r="4.500" fill="#7cc4ee" />
      <circle cx="-13" cy="-5.500" r="4.500" fill="#7cc4ee" />
      <path d="M-12 5C-4 2 11 2 16 5C12 16 -8 27 -20 27C-27 27 -23 14 -12 5Z" fill="#ff7f62" />
      <path d="M-50 -4C-58 -5 -63 -2 -62 1C-58 4 -48 3 -42 1Z" fill="#ff7f62" />
      <circle cx="51" cy="2" r="4" fill="#e2573b" />
      <ellipse class="prop" cx="54" cy="2" rx="2.600" ry="17" fill="#8aa4bb" />
    </g>
  </g>
</svg>

<style>
  svg {
    position: absolute;
    /* Posée sur la colline : le ciel peut être plus haut que la scène. */
    inset: auto 0 0;
    width: 100%;
    height: 540px;
    overflow: visible;
    pointer-events: none;
  }

  .route {
    opacity: 0;
    stroke: var(--trail);
    stroke-width: 3.5;
    stroke-linecap: round;
    stroke-dasharray: 0.1 10;
  }

  .prop {
    opacity: 0.55;
  }
</style>
