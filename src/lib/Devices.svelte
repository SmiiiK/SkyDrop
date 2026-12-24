<script lang="ts">
  // Le nom en haut, et la liste qui s'ouvre dessous : un clic, un clic, c'est changé.
  import { txt } from "./lang";
  import type { Device } from "./api";
  import Header from "./Header.svelte";

  type Props = {
    devices: Device[];
    /** L'appareil affiché : celui du transfert en cours, sinon celui qui est choisi. */
    current: Device;
    full: boolean;
    /** Un transfert est en cours : on ne change pas d'appareil. */
    locked: boolean;
    onselect: (id: string) => void;
    onforget: (id: string) => void;
    onadd: () => void;
  };
  let { devices, current, full, locked, onselect, onforget, onadd }: Props = $props();

  let open = $state(false);
  /** Appareil qu'on s'apprête à retirer : un second clic le confirme. */
  let leaving = $state<string | null>(null);
  let list = $state<HTMLElement>();
  let opener = $state<HTMLButtonElement>();

  $effect(() => {
    if (locked) close();
  });

  export const isOpen = () => open;

  export function close() {
    open = false;
    leaving = null;
  }

  function toggle() {
    leaving = null;
    open = !open;
  }

  function choose(id: string) {
    close();
    if (id !== current.id) onselect(id);
  }

  function remove(id: string) {
    leaving = null;
    if (devices.length === 1) open = false;
    onforget(id);
  }

  function keys(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === "Escape") {
      close();
      opener?.focus();
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const rows = [...(list?.querySelectorAll<HTMLElement>(".pick, .add") ?? [])];
    const at = rows.indexOf(document.activeElement as HTMLElement);
    rows[(at + step + rows.length) % rows.length]?.focus();
  }

  const status = $derived(current.online ? txt.connected : current.refused ? txt.linkLost : txt.offline);
</script>

<svelte:window onkeydown={keys} />

{#if open}
  <!-- Un clic à côté referme. Le clavier a la touche Échap. -->
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="veil" onclick={close}></div>
{/if}

<Header name={current.name} {status} online={current.online}>
  {#if !locked}
    <svg class={["chevron", { quiet: devices.length === 1 && !open, open }]} viewBox="0 0 12 12" aria-hidden="true">
      <path d="M2.500 4.500L6 8L9.500 4.500" />
    </svg>
  {/if}
</Header>
{#if !locked}
  <button
    bind:this={opener}
    class="opener"
    onclick={toggle}
    aria-label={txt.changeDevice(current.name)}
    aria-expanded={open}
  ></button>
{/if}

{#if open}
  <div class="menu" bind:this={list} role="group" aria-label={txt.devices}>
    {#each devices as d (d.id)}
      {#if leaving === d.id}
        <div class="row leaving">
          <span class="name">{d.name}</span>
          <button class="yes" onclick={() => remove(d.id)}>{txt.remove}</button>
          <button class="no" onclick={() => (leaving = null)}>{txt.keep}</button>
        </div>
      {:else}
        <div class={["row", { on: d.id === current.id }]}>
          <button class="pick" onclick={() => choose(d.id)} aria-current={d.id === current.id}>
            <span class={["dot", { online: d.online }]}></span>
            <span class={["name", { away: !d.online }]}>{d.name}</span>
            {#if !d.online}<small>{d.refused ? txt.linkLost : txt.offline}</small>{/if}
            {#if d.id === current.id}<svg class="tick" viewBox="0 0 20 20" aria-hidden="true"><path d="M4 10.500L8.300 15L16.500 5.500" /></svg>{/if}
          </button>
          <button class="cross" onclick={() => (leaving = d.id)} aria-label={txt.removeName(d.name)}>
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M6 6L14 14M14 6L6 14" /></svg>
          </button>
        </div>
      {/if}
    {/each}
    {#if full}
      <p>{txt.full}</p>
    {:else}
      <button class="add" onclick={() => (close(), onadd())}><b>+</b> {txt.addDevice}</button>
    {/if}
  </div>
{/if}

<style>
  .veil {
    position: absolute;
    inset: 0;
    z-index: 6;
  }

  .opener {
    position: absolute;
    z-index: 7;
    top: 30px;
    left: 50%;
    width: 280px;
    height: 50px;
    transform: translateX(-50%);
    border-radius: 16px;
  }

  :global(.low) .opener {
    top: 8px;
    left: 8px;
    width: 250px;
    transform: none;
  }

  :global(.low) .menu {
    top: 64px;
    left: 12px;
    margin-left: 0;
  }

  .chevron {
    flex: none;
    width: 13px;
    height: 13px;
    margin-left: -2px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition:
      transform 0.15s,
      opacity 0.15s;
  }

  .chevron.open {
    transform: rotate(180deg);
  }

  /* Un seul appareil : la flèche ne se montre qu'au survol, sans décaler le nom. */
  .chevron.quiet {
    margin-right: -19px;
    opacity: 0;
  }

  :global(header:has(+ .opener:hover)) .chevron.quiet,
  :global(header:has(+ .opener:focus-visible)) .chevron.quiet {
    opacity: 0.7;
  }

  .menu {
    position: absolute;
    z-index: 7;
    top: 88px;
    left: 50%;
    width: 280px;
    margin-left: -140px;
    padding: 7px;
    border-radius: 20px;
    background: var(--menu);
    box-shadow: 0 12px 34px rgb(15 35 70 / 0.26);
    animation: drop 0.13s ease-out both;
  }

  @keyframes drop {
    from {
      opacity: 0;
      transform: translateY(-6px);
    }
  }

  .row {
    position: relative;
    display: flex;
    align-items: center;
    height: 42px;
    border-radius: 14px;
  }

  .row:hover,
  .add:hover {
    background: var(--hover);
  }

  .row.on {
    background: var(--pick);
  }

  .pick {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 13px;
    padding: 0 12px 0 14px;
    text-align: left;
    border-radius: 14px;
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    font-size: 15px;
  }

  .away,
  small {
    color: var(--ink-soft);
  }

  small {
    font-size: 12.5px;
  }

  .tick {
    width: 18px;
    height: 18px;
    fill: none;
    stroke: var(--online);
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .cross {
    position: absolute;
    right: 6px;
    width: 30px;
    height: 30px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    opacity: 0;
  }

  .cross svg {
    width: 16px;
    height: 16px;
    fill: none;
    stroke: var(--ink-soft);
    stroke-width: 2;
    stroke-linecap: round;
  }

  /* La croix prend la place de la coche, seulement sous la souris. */
  .row:hover .cross,
  .cross:focus-visible {
    opacity: 1;
  }

  .row:hover .tick,
  .row:hover small,
  .row:has(.cross:focus-visible) .tick,
  .row:has(.cross:focus-visible) small {
    visibility: hidden;
  }

  /* Au doigt, rien ne se révèle au survol : tout est visible d'emblée. */
  @media (hover: none) {
    .row:hover,
    .add:hover {
      background: none;
    }

    .row.on {
      background: var(--pick);
    }

    .pick {
      padding-right: 42px;
    }

    .cross {
      opacity: 0.75;
    }

    .row:hover .tick,
    .row:hover small {
      visibility: visible;
    }

    .chevron.quiet {
      margin-right: 0;
      opacity: 0.7;
    }
  }

  .leaving {
    padding: 0 6px 0 14px;
    gap: 6px;
  }

  .yes,
  .no {
    padding: 5px 10px;
    border-radius: 99px;
    font-weight: 600;
    font-size: 13px;
  }

  .yes {
    background: var(--accent);
    color: var(--on-accent);
  }

  .add {
    width: 100%;
    height: 42px;
    margin-top: 3px;
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 0 12px;
    border-radius: 14px;
    font-weight: 600;
    font-size: 15px;
    color: var(--accent);
  }

  .add b {
    width: 14px;
    font-size: 19px;
    line-height: 1;
    text-align: center;
  }

  .menu p {
    margin: 7px 14px 6px;
    font-size: 13px;
    color: var(--ink-soft);
  }
</style>
