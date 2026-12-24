<script lang="ts">
  import { txt } from "./lang";
  import type { api as Api, Snapshot } from "./api";

  let { snap, api }: { snap: Snapshot; api: typeof Api } = $props();

  const first = $derived(snap.devices.length === 0);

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
      // Certains claviers à chiffres n'ont que la virgule.
      await api.pair(manual ? address.replaceAll(",", ".") : target!, digits);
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
  {#if !first}
    <button class="back" onclick={() => api.pairing(false)}>
      <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M7.500 2.500L4 6L7.500 9.500" /></svg>{txt.back}
    </button>
  {/if}
  <h1>{first ? txt.linkFirst : txt.linkAnother}</h1>
  <p>{txt.once}</p>

  <div class="ways">
  <section>
    <h2>{txt.thisCode}</h2>
    {#if snap.code}
      <output>{snap.code.slice(0, 3)} {snap.code.slice(3)}</output>
    {:else}
      <button class="pill" onclick={() => api.pairing(true)}>{txt.newCode}</button>
    {/if}
    <dl>
      <dt>{txt.apps}</dt>
      <dd>
        {txt.typeIt}{#if manual && snap.addresses.length}<br /><small>{txt.ip} {snap.addresses.join(txt.or)}</small>{/if}
      </dd>
      {#if snap.web.length}
        <dt>{txt.browser} <small>{txt.noInstall}</small></dt>
        <dd>
          {txt.open} <b>{snap.web[0]}</b>
          {#if snap.web.length > 1}<br /><small>{txt.or.trim()} {snap.web.slice(1).join(txt.or)}</small>{/if}
        </dd>
      {/if}
    </dl>
  </section>

  <section>
    <h2>{txt.otherCode}</h2>
    {#if manual}
      <input class="ip" bind:value={address} inputmode="decimal" autocomplete="off" placeholder={txt.ipExample} aria-label={txt.otherIp} />
    {:else if snap.nearby.length > 1}
      <div class="list" role="radiogroup" aria-label={txt.found}>
        {#each snap.nearby as n (n.id)}
          <button role="radio" aria-checked={target === n.id} class={{ on: target === n.id }} onclick={() => (chosen = n.id)}>{n.name}</button>
        {/each}
      </div>
    {:else if targetName}
      <span class="found">{targetName}</span>
    {:else}
      <span class="search">{txt.searching}</span>
    {/if}

    {#if manual || target}
      <form onsubmit={submit}>
        <input class="code" bind:value={code} oninput={typed} inputmode="numeric" maxlength="7" placeholder="000 000" aria-label={txt.sixDigits} disabled={busy} />
        <button class="pill go" disabled={!ready || busy}>{busy ? "…" : txt.link}</button>
      </form>
    {/if}
    {#if error}<span class="error" role="alert">{error}</span>{/if}
    <button class="link" onclick={() => ((manual = !manual), (error = ""))}>
      {manual ? txt.searchAuto : txt.enterIp}
    </button>
  </section>
  </div>
</main>

<style>
  main {
    position: absolute;
    z-index: 4;
    inset: 38px 26px auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    text-align: center;
    max-width: 380px;
    margin: 0 auto;
  }

  .back {
    position: absolute;
    top: -5px;
    left: -10px;
    padding: 9px 10px;
    display: flex;
    align-items: center;
    gap: 3px;
    font-weight: 600;
  }

  .back svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .ways {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  /* Écran bas et large : les deux façons de faire côte à côte. */
  :global(.low) main {
    inset: 14px 20px auto;
    max-width: 760px;
  }

  :global(.low) .ways {
    flex-direction: row;
    align-items: stretch;
  }

  :global(.low) section {
    flex: 1;
    min-width: 0;
    justify-content: center;
  }

  h1 {
    margin: 0;
    font-size: 20px;
  }

  p {
    margin: -9px 8px 0;
    text-wrap: balance;
    color: var(--ink-soft);
  }

  section {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 9px;
    padding: 13px 18px;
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

  dl {
    align-self: stretch;
    margin: 1px 0 0;
  }

  dt {
    font-weight: 700;
  }

  dt small {
    font-weight: 400;
  }

  dd {
    margin: 0;
  }

  dd + dt {
    margin-top: 7px;
    padding-top: 7px;
    border-top: 1px solid var(--line);
  }

  dd b,
  dd small {
    user-select: text;
    -webkit-user-select: text;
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
    max-height: 70px;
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
    background: var(--field);
    text-align: center;
    user-select: text;
    -webkit-user-select: text;
  }

  input::placeholder {
    color: var(--hint);
  }

  .ip {
    width: 250px;
    max-width: 100%;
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
