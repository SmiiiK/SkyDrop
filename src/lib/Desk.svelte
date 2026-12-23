<script lang="ts">
  // La fenêtre de l'ordinateur, une fois au moins un appareil relié.
  import { onMount } from "svelte";
  import type { api as Api, Snapshot } from "./api";
  import Devices from "./Devices.svelte";
  import Flight from "./Flight.svelte";
  import Mail from "./Mail.svelte";
  import Pairing from "./Pairing.svelte";
  import type { Note, Transfer } from "./transfer";
  import Zone from "./Zone.svelte";

  let { snap, api }: { snap: Snapshot; api: typeof Api } = $props();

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
      await api.setAddress(selected.id, address);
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
    take="Voir dans Téléchargements"
    oncancel={api.cancel}
    onreveal={api.reveal}
    onbusy={(yes) => (flying = yes)}
    {covered}
  >
    {#snippet idle({ dragging }: { dragging: boolean })}
      <Zone {dragging}>
        {#if selected.refused}
          <strong>{selected.name} ne reconnaît plus cet ordinateur</strong>
          <button class="pill" onclick={() => api.pairing(true)}>Relier à nouveau</button>
        {:else if selected.online || dragging}
          <strong>{dragging ? "Lâche, ça part !" : "Glisse tes fichiers ici"}</strong>
          <span>{dragging ? "" : "Fichiers et dossiers partent aussitôt"}</span>
        {:else}
          <strong>En attente de {selected.name}</strong>
          {#if selected.phone}
            <span>Ouvre ta page SkyDrop sur ce téléphone</span>
            {#if snap.web.length}<span class="address">{snap.web.join(" ou ")}</span>{/if}
          {:else if asking === selected.id}
            <form onsubmit={saveAddress}>
              <!-- svelte-ignore a11y_autofocus -->
              <input bind:value={address} placeholder="192.168.1.20" aria-label="Adresse IP de {selected.name}" autofocus />
              <button class="pill">OK</button>
            </form>
            {#if wrong}<span role="alert">{wrong}</span>{/if}
          {:else}
            <span>Ouvre SkyDrop sur cet ordinateur</span>
            <button class="link" onclick={() => ((asking = selected.id), (address = ""), (wrong = ""))}>Saisir son adresse IP</button>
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
