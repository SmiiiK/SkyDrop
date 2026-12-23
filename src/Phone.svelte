<script lang="ts">
  // La page du téléphone. Elle appartient à un seul ordinateur : celui qui la sert.
  import { onMount, tick } from "svelte";
  import Flight from "./lib/Flight.svelte";
  import Header from "./lib/Header.svelte";
  import Mail from "./lib/Mail.svelte";
  import PhoneCode from "./lib/PhoneCode.svelte";
  import { Refusal, remote, type View } from "./lib/remote";
  import Sky from "./lib/Sky.svelte";
  import { ratio, type Transfer } from "./lib/transfer";
  import Zone from "./lib/Zone.svelte";

  let view = $state<View | null>(null);
  /** Inconnu tant que l'ordinateur n'a pas répondu. */
  let paired = $state<boolean | null>(null);
  let online = $state(false);
  let flight = $state<Flight>();
  let mail = $state<Mail>();
  let picker = $state<HTMLInputElement>();
  let covered = $state(false);
  let flying = $state(false);
  let notice = $state("");
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;

  /** Envoi en cours depuis cette page. */
  let sending: { id: number | null } | null = null;
  /** Colis posé sur la colline, puis en train d'être enregistré. */
  let landed: number | null = null;
  let taking = $state<{ id: number; active: boolean; at: number } | null>(null);
  let saved = $state(false);
  let savedTimer: ReturnType<typeof setTimeout> | undefined;
  /** Dernier transfert dont la fin a déjà été racontée. */
  let told = 0;

  // ---- État -----------------------------------------------------------------

  let alive = true;
  let current: AbortController | null = null;

  async function listenLoop() {
    let version: number | null = null;
    while (alive) {
      const abort = (current = new AbortController());
      // Une demande qui ne répond plus du tout vient d'un réseau perdu.
      const limit = setTimeout(() => abort.abort(), 15000);
      let wait = 90;
      try {
        const next = await remote.state(version, abort.signal);
        const first = view === null;
        version = next.version;
        view = next;
        online = true;
        if (paired !== true) {
          paired = true;
          await tick();
        }
        follow(next, first);
      } catch (e) {
        version = null;
        if (e instanceof Refusal && e.status === 401) {
          paired = false;
          view = null;
          online = false;
          return;
        }
        // Au retour sur la page, l'ancienne demande est jetée : ce n'est pas une panne.
        if (current === abort && !abort.signal.aborted) lost();
        wait = abort.signal.aborted ? 0 : 1200;
      } finally {
        clearTimeout(limit);
      }
      await new Promise((r) => setTimeout(r, wait));
    }
  }

  function lost() {
    online = false;
    // Les derniers chiffres reçus ne sont plus vrais.
    const t = view?.transfer;
    if (t && t.id !== told && t.direction === "receive") {
      flight?.update({ ...t, direction: "send", phase: "waiting", speed: 0 });
    }
  }

  function follow(v: View, first: boolean) {
    if (v.note !== null) mail?.receive({ id: v.note });
    const t = v.transfer;
    if (!t) return;
    const over = t.phase === "done" || t.phase === "failed";
    // Déjà fini avant l'ouverture de la page : c'est de l'histoire ancienne.
    if (first && over) told = t.id;
    if (t.id === told) return;
    if (over) told = t.id;
    // Vu d'ici, tout est dans l'autre sens.
    const mine: Transfer = { ...t, peer: v.computer, error: words(t) };
    if (t.direction === "receive") flight?.update({ ...mine, direction: "send" });
    else incoming(mine, over);
  }

  function incoming(t: Transfer, over: boolean) {
    if (t.phase === "offered") {
      // Le téléchargement a été refusé ou coupé : le colis revient.
      const lost = taking && (taking.active || performance.now() - taking.at > 6000);
      if (lost) landed = taking = null;
      if (landed !== t.id && !taking) {
        landed = t.id;
        saved = false;
        flight?.update({ ...t, direction: "receive", phase: "done" });
      }
    } else if (over) {
      if (t.phase === "done") {
        saved = true;
        clearTimeout(savedTimer);
        savedTimer = setTimeout(() => (saved = false), 20000);
      } else {
        flight?.dismiss(t.id);
        if (taking || landed === t.id) say(t.error ?? "");
      }
      landed = taking = null;
    } else if (taking) {
      taking.active = true;
    }
  }

  /** L'ordinateur raconte l'annulation de son point de vue : on inverse. */
  function words(t: Transfer): string | null {
    if (!t.cancelled) return t.error;
    return t.error === "Envoi annulé." ? `Annulé depuis ${view?.computer}.` : "Envoi annulé.";
  }

  function say(text: string) {
    clearTimeout(noticeTimer);
    notice = text;
    noticeTimer = setTimeout(() => (notice = ""), 4500);
  }

  async function attempt(action: Promise<unknown>) {
    try {
      await action;
    } catch (e) {
      say(e instanceof Refusal ? e.message : "L’ordinateur ne répond pas.");
    }
  }

  // ---- Fichiers ---------------------------------------------------------------

  async function send() {
    const files = [...(picker?.files ?? [])];
    if (picker) picker.value = "";
    if (!files.length || sending) return;
    saved = false;
    const mine = (sending = { id: null as number | null });
    try {
      await remote.send(files, (id) => (mine.id = id));
    } catch (e) {
      // Une annulation se voit déjà à l'écran.
      if (e instanceof Refusal && e.status !== 410) say(e.message);
      if (mine.id !== null) remote.stop(mine.id).catch(() => {});
    } finally {
      sending = null;
    }
  }

  function refuse() {
    // Déjà raconté : c'est nous qui venons de le décider.
    if (landed !== null) flight?.dismiss(landed);
    told = landed ?? told;
    landed = null;
    attempt(remote.refuse());
  }

  function take(id: number) {
    if (!view?.parcel || view.transfer?.id !== id) return;
    taking = { id, active: false, at: performance.now() };
    // Un simple lien : c'est le navigateur qui enregistre, même un énorme fichier.
    location.href = view.parcel;
  }

  // ---- Texte ------------------------------------------------------------------

  async function sendText() {
    let text = "";
    try {
      text = await navigator.clipboard.readText();
    } catch {
      throw "Touche « Coller » quand le téléphone le demande.";
    }
    if (!text.trim()) throw "Rien à coller. Copie d’abord un texte.";
    try {
      await remote.sendText(text);
    } catch (e) {
      throw e instanceof Refusal ? e.message : "L’ordinateur ne répond pas.";
    }
  }

  async function copyText(id: number) {
    try {
      // La copie doit commencer pendant le geste : le texte arrive juste après.
      const text = remote.text(id).then((t) => new Blob([t], { type: "text/plain" }));
      await navigator.clipboard.write([new ClipboardItem({ "text/plain": text })]);
    } catch {
      throw "Impossible de copier. Réessaie.";
    }
    remote.dropText(id).catch(() => {});
  }

  // ---- Vie de la page -----------------------------------------------------------

  // Un téléphone qui s'endort coupe le réseau : on le garde éveillé le temps du transfert.
  $effect(() => {
    if (!(flying || taking) || !("wakeLock" in navigator)) return;
    let lock: WakeLockSentinel | null = null;
    let done = false;
    const hold = async () => {
      if (document.hidden) return;
      try {
        lock = await navigator.wakeLock.request("screen");
        if (done) lock.release();
      } catch {
        // Refusé, par exemple batterie faible : le transfert reprendra tout seul.
      }
    };
    hold();
    document.addEventListener("visibilitychange", hold);
    return () => {
      done = true;
      lock?.release();
      document.removeEventListener("visibilitychange", hold);
    };
  });

  onMount(() => {
    listenLoop();
    const seen = () => {
      document.documentElement.classList.toggle("paused", document.hidden);
      // La demande gardée pendant le sommeil est peut-être morte : on recommence.
      if (!document.hidden) current?.abort();
    };
    const leave = () => {
      if (sending?.id != null) remote.leave(sending.id);
    };
    document.addEventListener("visibilitychange", seen);
    addEventListener("pagehide", leave);
    return () => {
      alive = false;
      current?.abort();
      clearTimeout(noticeTimer);
      clearTimeout(savedTimer);
      document.removeEventListener("visibilitychange", seen);
      removeEventListener("pagehide", leave);
    };
  });

  const percent = $derived(view?.transfer ? Math.floor(ratio(view.transfer) * 100) : 0);
  const status = $derived(!online ? "Hors ligne" : view?.busy ? `Occupé avec ${view.busy}` : "Connecté");
</script>

<div class="page">
  <Sky />
  {#if paired === false}
    <PhoneCode onpaired={() => ((paired = null), listenLoop())} />
  {:else if paired && view}
    <Header name={view.computer} {status} {online} />
    <Flight
      bind:this={flight}
      take="Touche pour l’enregistrer"
      oncancel={(id) => attempt(remote.stop(id))}
      onreveal={take}
      onrefuse={refuse}
      onbusy={(yes) => (flying = yes)}
      {covered}
    >
      {#snippet idle()}
        <Zone>
          {#if taking}
            <strong>{taking.active ? `Enregistrement… ${percent} %` : "Accepte le téléchargement"}</strong>
            <span>Dans tes téléchargements</span>
          {:else if !online}
            <strong>{view?.computer} ne répond pas</strong>
            <span>Vérifie que SkyDrop y est ouvert<br />et que tu es sur le même Wi-Fi.</span>
          {:else if view?.busy}
            <strong>Un instant…</strong>
            <span>Tu pourras envoyer dès<br />que son transfert est fini.</span>
          {:else}
            <button class="touch" onclick={() => picker?.click()}>
              <span class="plus"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5V19M5 12H19" /></svg></span>
              <strong>Touche pour envoyer</strong>
              <span>Photos, vidéos ou fichiers</span>
            </button>
            {#if saved}
              <button class="link again" onclick={() => ((saved = false), attempt(remote.again()))}>Pas reçu ? Recommencer</button>
            {/if}
          {/if}
        </Zone>
      {/snippet}
    </Flight>
    <Mail
      bind:this={mail}
      online={online && !view.busy}
      onsend={sendText}
      oncopy={copyText}
      ondiscard={(id) => remote.dropText(id).catch(() => {})}
      onshown={(yes) => (covered = yes)}
    />
    <input bind:this={picker} type="file" multiple hidden onchange={send} />
  {/if}
  {#if notice}<p class="notice" role="alert">{notice}</p>{/if}
</div>

<style>
  /* Tenu à l'horizontale, l'écran est trop bas : on peut faire défiler. */
  :global(html),
  :global(body),
  :global(#app) {
    overflow: visible;
  }

  /* Ce qui dépasse derrière la barre du navigateur prolonge la colline. */
  :global(html) {
    background: var(--hill-near);
  }

  :global(body) {
    background: none;
    font-size: 15px;
    touch-action: manipulation;
    -webkit-tap-highlight-color: transparent;
  }

  /* Les barres du navigateur vont et viennent : dvh suit la place qui reste. */
  .page {
    position: relative;
    height: 100dvh;
    min-height: 480px;
    overflow: hidden;
  }

  .touch {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    border-radius: 28px;
  }

  .touch strong {
    font-size: 19px;
  }

  .touch > span:last-child {
    color: var(--ink-soft);
  }

  .plus {
    width: 66px;
    height: 66px;
    margin-bottom: 10px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--accent);
    transition: transform 0.12s;
  }

  .touch:active .plus {
    transform: scale(0.93);
  }

  .plus svg {
    width: 32px;
    height: 32px;
    fill: none;
    stroke: var(--on-accent);
    stroke-width: 2.2;
    stroke-linecap: round;
  }

  .again {
    position: absolute;
    bottom: 10px;
    padding: 8px;
  }

  .notice {
    position: absolute;
    z-index: 8;
    top: 88px;
    left: 50%;
    width: max-content;
    max-width: 350px;
    margin: 0;
    padding: 9px 17px;
    transform: translateX(-50%);
    border-radius: 18px;
    background: var(--sheet);
    font-weight: 600;
    text-align: center;
    box-shadow: 0 8px 24px rgb(15 35 70 / 0.2);
  }
</style>
