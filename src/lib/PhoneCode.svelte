<script lang="ts">
  // La première visite : le code affiché sur l'ordinateur, une seule fois.
  import { txt } from "./lang";
  import { kind, Refusal, remote } from "./remote";

  let { onpaired }: { onpaired: () => void } = $props();

  let code = $state("");
  let error = $state("");
  let busy = $state(false);
  let focused = $state(false);

  async function typed() {
    code = code.replace(/\D/g, "").slice(0, 6);
    if (code) error = "";
    if (code.length < 6 || busy) return;
    busy = true;
    try {
      await remote.pair(code, kind());
      onpaired();
    } catch (e) {
      error = e instanceof Refusal ? e.message : txt.noAnswer;
      code = "";
    } finally {
      busy = false;
    }
  }
</script>

<main>
  <h1>{txt.linkBrowser}</h1>
  <p>{txt.typeCode}<br />{txt.onlyOnce}</p>
  <label class={{ focused, busy }}>
    {#each { length: 6 } as _, i (i)}
      <b class={{ next: i === code.length, gap: i === 3 }}>{code[i] ?? ""}</b>
    {/each}
    <!-- Un vrai champ, invisible, posé sur les cases : le clavier des chiffres s'ouvre. -->
    <input
      bind:value={code}
      oninput={typed}
      onfocus={() => (focused = true)}
      onblur={() => (focused = false)}
      inputmode="numeric"
      autocomplete="off"
      maxlength="7"
      disabled={busy}
      aria-label={txt.sixDigits}
    />
  </label>
  <p class={{ error }} role="status">{error || txt.bookmark}</p>
</main>

<style>
  main {
    position: absolute;
    inset: 90px 20px auto;
    text-align: center;
  }

  :global(.low) main {
    top: 40px;
  }

  h1 {
    margin: 0 0 6px;
    font-size: 24px;
  }

  p {
    margin: 0;
    color: var(--ink-soft);
  }

  label {
    position: relative;
    display: flex;
    justify-content: center;
    gap: 8px;
    margin: 24px 0 20px;
  }

  b {
    width: 46px;
    height: 60px;
    display: grid;
    place-items: center;
    border-radius: 14px;
    background: var(--card);
    box-shadow: inset 0 0 0 1px var(--line);
    font-size: 29px;
    font-variant-numeric: tabular-nums;
  }

  .gap {
    margin-left: 10px;
  }

  .focused .next {
    box-shadow: inset 0 0 0 2px var(--accent);
  }

  .busy {
    opacity: 0.6;
  }

  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border: 0;
    opacity: 0;
    font-size: 20px;
  }

  .error {
    color: var(--accent);
    font-weight: 600;
  }
</style>
