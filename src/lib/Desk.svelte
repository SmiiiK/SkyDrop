<script lang="ts">
  // La fenêtre de l'ordinateur, une fois au moins un appareil relié.
  import { txt } from "./lang";
  import { onMount } from "svelte";
  import type { api as Api, Shared, Snapshot } from "./api";
  import Devices from "./Devices.svelte";
  import Flight from "./Flight.svelte";
  import Mail from "./Mail.svelte";
  import Pairing from "./Pairing.svelte";
  import Plus from "./Plus.svelte";
  import type { Note, Transfer } from "./transfer";
  import Zone from "./Zone.svelte";

  type Props = {
    snap: Snapshot;
    api: typeof Api;
    /** Au doigt, on choisit ses fichiers au lieu de les glisser. */
    touch?: boolean;
    /** Partagé depuis une autre app, et pas encore envoyé. */
    shared?: Shared | null;
  };
  let { snap, api, touch = false, shared = $bindable(null) }: Props = $props();

  let flight = $state<Flight>();
  let mail = $state<Mail>();
  let list = $state<Devices>();
  /** Une feuille reçue occupe le milieu. */
  let covered = $state(false);
  let flying = $state(false);
  let notice = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;

  let asking = $state<string | null>(null);
  let address = $state("");
  let wrong = $state("");

  const locked = $derived(flying || snap.busy !== null);
  const selected = $derived(snap.devices.find((d) => d.id === snap.selected) ?? snap.devices[0]);
  /** Celui qui transfère, même s'il n'est pas celui qu'on a choisi. */
  const current = $derived(snap.devices.find((d) => d.id === snap.busy) ?? selected);
  const pairing = $derived(snap.pairing && !locked);

  export function update(t: Transfer) {
    flight?.update(t);
  }

  export function receive(n: Note) {
    mail?.receive(n);
  }

  export function paste() {
    if (!pairing) mail?.send();
  }

  /** Bouton Retour d'Android : referme ce qui est ouvert, et dit s'il l'a fait. */
  export function back() {
    if (pairing) api.pairing(false);
    else if (list?.isOpen()) list.close();
    else if (asking) asking = null;
    else if (shared) forget();
    else return false;
    return true;
  }

  // Un seul appareil : inutile de demander à qui. Ça part dès qu'il est là.
  const alone = $derived(snap.devices.length === 1);
  let refused = $state<Shared | null>(null);
  $effect(() => {
    if (shared && shared !== refused && alone && selected.online && !locked && !pairing) sendShared(selected.id);
  });

  // Ce qu'on vient de partager passe devant la liste.
  $effect(() => {
    if (shared) list?.close();
  });

  async function sendShared(to: string) {
    const mine = shared;
    refused = mine;
    if ((await attempt(api.sendShared(to))) && shared === mine) shared = null;
  }

  function forget() {
    shared = null;
    api.dropShared();
  }

  type Point = { x: number; y: number };

  export function drag(at: Point | null) {
    if (pairing) return;
    if (at) list?.close();
    flight?.drag(at !== null);
  }

  /** Part vers l'appareil choisi. */
  export async function drop(at: Point) {
    if (pairing) return;
    flight?.drag(false, at);
    await attempt(api.sendDropped());
  }

  async function attempt(action: Promise<void>) {
    try {
      await action;
      return true;
    } catch (e) {
      clearTimeout(timer);
      notice = String(e);
      timer = setTimeout(() => (notice = ""), 4500);
      return false;
    }
  }

  async function saveAddress(e: Event) {
    e.preventDefault();
    wrong = "";
    try {
      await api.setAddress(selected.id, address.replaceAll(",", "."));
      asking = null;
    } catch (err) {
      wrong = String(err);
    }
  }

  onMount(() => () => clearTimeout(timer));
</script>

<div class={{ away: pairing }}>
  <Devices
    bind:this={list}
    devices={snap.devices}
    {current}
    full={snap.full}
    {locked}
    onselect={(id) => attempt(api.select(id))}
    onforget={(id) => attempt(api.forget(id))}
    onadd={() => api.pairing(true)}
  />

  <Flight
    bind:this={flight}
    take={txt.showDownloads}
    oncancel={api.cancel}
    onreveal={api.reveal}
    onbusy={(yes) => (flying = yes)}
    {covered}
    urgent={shared !== null && !(alone && selected.online && shared !== refused)}
  >
    {#snippet idle({ dragging }: { dragging: boolean })}
      <Zone {dragging}>
        {#if shared && !(alone && selected.refused)}
          <strong class="what">{shared.name ?? (shared.text ? txt.sharedText : txt.items(shared.items))}</strong>
          {#if alone && !selected.online}
            <span>{txt.waitingFor(selected.name)}</span>
          {:else}
            <span>{txt.sendTo}</span>
            <div class="targets">
              {#each snap.devices as d (d.id)}
                <button class="pill" disabled={!d.online} onclick={() => sendShared(d.id)}>
                  <span class={["dot", { online: d.online }]}></span><span>{d.name}</span>
                </button>
              {/each}
            </div>
          {/if}
          <button class="link" onclick={forget}>{txt.cancel}</button>
        {:else if selected.refused}
          <strong>{txt.forgotten(selected.name)}</strong>
          <button class="pill" onclick={() => api.pairing(true)}>{txt.linkAgain}</button>
        {:else if selected.online && touch}
          <Plus label={txt.tapToSend} hint={txt.whatToSend} onclick={() => attempt(api.pick())} />
        {:else if selected.online || dragging}
          <strong>{dragging ? txt.release : txt.dropHere}</strong>
          <span>{dragging ? "" : txt.dropHint}</span>
        {:else}
          <strong>{txt.waitingFor(selected.name)}</strong>
          {#if selected.phone}
            <span>{txt.openPage}</span>
            {#if snap.web.length}<span class="address">{snap.web.join(txt.or)}</span>{/if}
          {:else if asking === selected.id}
            <form onsubmit={saveAddress}>
              <!-- svelte-ignore a11y_autofocus -->
              <input bind:value={address} inputmode="decimal" autocomplete="off" placeholder="192.168.1.20" aria-label={txt.ipOf(selected.name)} autofocus />
              <button class="pill">OK</button>
            </form>
            {#if wrong}<span role="alert">{wrong}</span>{/if}
          {:else}
            <span>{txt.openApp}</span>
            <button class="link" onclick={() => ((asking = selected.id), (address = ""), (wrong = ""))}>{txt.enterItsIp}</button>
          {/if}
        {/if}
      </Zone>
    {/snippet}
  </Flight>
</div>

<!-- Le texte part vers l'appareil choisi : pas de bouton tant qu'un autre occupe l'écran. -->
<Mail
  bind:this={mail}
  online={selected.online && current.id === selected.id && !pairing}
  onsend={api.sendClipboard}
  oncopy={api.copyNote}
  ondiscard={api.dropNote}
  onshown={(yes) => (covered = yes)}
/>

{#if pairing}
  <Pairing {snap} {api} />
{/if}

{#if notice}<p class="notice" role="alert">{notice}</p>{/if}

<style>
  .away {
    visibility: hidden;
  }

  .what {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .targets {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 9px;
    max-width: 100%;
    margin-top: 6px;
  }

  .targets .pill {
    display: flex;
    align-items: center;
    gap: 9px;
    max-width: 100%;
    padding: 9px 16px;
  }

  .targets .pill:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .targets span:last-child {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .address {
    font-weight: 700;
    user-select: text;
    -webkit-user-select: text;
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

  .notice {
    position: absolute;
    z-index: 8;
    top: 84px;
    left: 50%;
    width: max-content;
    max-width: 340px;
    margin: 0;
    padding: 8px 16px;
    transform: translateX(-50%);
    border-radius: 18px;
    background: var(--sheet);
    font-weight: 600;
    text-align: center;
    box-shadow: 0 8px 24px rgb(15 35 70 / 0.2);
  }
</style>
