<script lang="ts">
  import { api, type Snapshot } from "./api";

  let { state: snap }: { state: Snapshot } = $props();

  let chosen = $state<string | null>(null);
  let manual = $state(false);
  let address = $state("");
  let code = $state("");
  let error = $state("");
  let busy = $state(false);

  // Un seul ordinateur trouvé : inutile de demander lequel.
  const target = $derived(chosen ?? (snap.nearby.length === 1 ? snap.nearby[0].id : null));
  const targetName = $derived(snap.nearby.find((n) => n.id === target)?.name);
  const digits = $derived(code.replace(/\D/g, "").slice(0, 6));
  const ready = $derived(digits.length === 6 && (manual ? address.trim() !== "" : target !== null));

  async function submit(e?: Event) {
    e?.preventDefault();
    if (!ready || busy) return;
    busy = true;
    error = "";
    try {
      await api.pair(manual ? address : target!, digits);
    } catch (err) {
      error = String(err);
      code = "";
    } finally {
      busy = false;
    }
  }

  function typed() {
    error = "";
    if (!manual && digits.length === 6) submit();
  }
</script>

<main>
  <h1>Relie tes deux ordinateurs</h1>
  <p>Une seule fois. Il suffit de taper d’un côté le code affiché de l’autre.</p>

  <section>
    <h2>Le code de cet ordinateur</h2>
    {#if snap.code}
      <output>{snap.code.slice(0, 3)} {snap.code.slice(3)}</output>
    {:else}
      <button class="pill" onclick={() => api.newCode()}>Afficher un nouveau code</button>
    {/if}
    {#if snap.addresses.length}
      <small>Adresse IP : {snap.addresses.join(" ou ")}</small>
    {/if}
  </section>

  <section>
    <h2>Ou tape le code de l’autre</h2>
    {#if manual}
      <input class="ip" bind:value={address} placeholder="Adresse IP, ex. 192.168.1.20" aria-label="Adresse IP de l’autre ordinateur" />
    {:else if snap.nearby.length > 1}
      <div class="list" role="radiogroup" aria-label="Ordinateurs trouvés">
        {#each snap.nearby as n (n.id)}
          <button role="radio" aria-checked={target === n.id} class={{ on: target === n.id }} onclick={() => (chosen = n.id)}>{n.name}</button>
        {/each}
      </div>
    {:else if targetName}
      <span class="found">{targetName}</span>
    {:else}
      <span class="search">Recherche… Ouvre Skydrop sur l’autre ordinateur.</span>
    {/if}

    {#if manual || target}
      <form onsubmit={submit}>
        <input class="code" bind:value={code} oninput={typed} inputmode="numeric" maxlength="7" placeholder="000 000" aria-label="Code à 6 chiffres" disabled={busy} />
        <button class="pill go" disabled={!ready || busy}>{busy ? "…" : "Relier"}</button>
      </form>
    {/if}
    {#if error}<span class="error" role="alert">{error}</span>{/if}
    <button class="link" onclick={() => ((manual = !manual), (error = ""))}>
      {manual ? "Chercher automatiquement" : "Saisir l’adresse IP"}
    </button>
  </section>
</main>

<style>
  main {
    position: absolute;
    inset: 40px 26px auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    text-align: center;
  }

  h1 {
    margin: 0;
    font-size: 20px;
  }

  p {
    margin: -8px 8px 2px;
    color: var(--ink-soft);
  }

  section {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 9px;
    padding: 15px 18px;
    border-radius: 22px;
    background: var(--card);
  }

  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  output {
    font-size: 38px;
    line-height: 1.05;
    font-weight: 700;
    letter-spacing: 0.05em;
    font-variant-numeric: tabular-nums;
  }

  small,
  .search {
    color: var(--ink-soft);
  }

  .found {
    font-size: 17px;
    font-weight: 700;
  }

  .list {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 6px;
    max-height: 76px;
    overflow: auto;
  }

  .list button {
    padding: 5px 12px;
    border: 1px solid var(--line);
    border-radius: 99px;
  }

  .list .on {
    background: var(--ink);
    color: var(--sky-mid);
  }

  form {
    display: flex;
    gap: 8px;
  }

  input {
    padding: 8px 14px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: color-mix(in srgb, var(--card) 60%, transparent);
    text-align: center;
    user-select: text;
    -webkit-user-select: text;
  }

  input::placeholder {
    color: color-mix(in srgb, var(--ink-soft) 75%, transparent);
  }

  .ip {
    width: 250px;
  }

  .code {
    width: 140px;
    font-size: 18px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .go {
    background: var(--accent);
    color: var(--on-accent);
  }

  .go:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .error {
    color: var(--accent);
    font-weight: 600;
  }
</style>
