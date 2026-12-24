<script lang="ts">
  // La page pour navigateur. Elle appartient à un seul appareil : celui qui la sert.
  import { txt } from "./lib/lang";
  import { onMount, tick } from "svelte";
  import Flight from "./lib/Flight.svelte";
  import Header from "./lib/Header.svelte";
  import Mail from "./lib/Mail.svelte";
  import Plus from "./lib/Plus.svelte";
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
  /** Une souris : on clique, ou on glisse ses fichiers. */
  const mouse = matchMedia("(hover: hover) and (pointer: fine)").matches;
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
    const mine: Transfer = { ...t, peer: v.computer, error: v.error };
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

  function say(text: string) {
    clearTimeout(noticeTimer);
    notice = text;
    noticeTimer = setTimeout(() => (notice = ""), 4500);
  }

  async function attempt(action: Promise<unknown>) {
    try {
      await action;
    } catch (e) {
      say(e instanceof Refusal ? e.message : txt.noAnswer);
    }
  }

  // ---- Fichiers ---------------------------------------------------------------

  const free = () => paired === true && online && view !== null && !view.busy && !sending && !flying && !taking;

  let over = false;
  let overTimer: ReturnType<typeof setTimeout> | undefined;

  function hover(on: boolean) {
    clearTimeout(overTimer);
    // Tant qu'on survole, le navigateur le répète sans arrêt. Le silence veut
    // dire qu'on est reparti : bien plus sûr que d'attendre qu'il le dise.
    if (on) overTimer = setTimeout(() => hover(false), 700);
    if (on !== over) flight?.drag((over = on));
  }

  /** Sans ça, un fichier lâché ici remplacerait la page. */
  function drag(e: DragEvent) {
    e.preventDefault();
    if (e.type !== "drop") return hover(free());
    clearTimeout(overTimer);
    over = false;
    const all = [...(e.dataTransfer?.items ?? [])].filter((i) => i.kind === "file");
    const files = all.filter((i) => !i.webkitGetAsEntry()?.isDirectory).map((i) => i.getAsFile());
    if (!free() || !all.length) return flight?.drag(false);
    // Un navigateur ne sait pas envoyer un dossier entier.
    if (!files.length) return flight?.drag(false), say(txt.noFolder);
    const app = document.getElementById("app")!;
    const z = app.getBoundingClientRect().width / app.offsetWidth;
    // La scène fait 400 sur 540, posée en bas et au milieu.
    flight?.drag(false, { x: e.clientX / z - (app.offsetWidth - 400) / 2, y: e.clientY / z - (app.offsetHeight - 540) });
    send(files.filter((f) => f !== null));
  }

  function picked() {
    const files = [...(picker?.files ?? [])];
    if (picker) picker.value = "";
    send(files);
  }

  async function send(files: File[]) {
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
      throw txt.allowPaste;
    }
    if (!text.trim()) throw txt.nothingToPaste;
    try {
      await remote.sendText(text);
    } catch (e) {
      throw e instanceof Refusal ? e.message : txt.noAnswer;
    }
  }

  async function copyText(id: number) {
    try {
      // La copie doit commencer pendant le geste : le texte arrive juste après.
      const text = remote.text(id).then((t) => new Blob([t], { type: "text/plain" }));
      await navigator.clipboard.write([new ClipboardItem({ "text/plain": text })]);
    } catch {
      throw txt.cantCopy;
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
  const status = $derived(!online ? txt.offline : view?.busy ? txt.busyWith(view.busy) : txt.connected);
</script>

<svelte:window ondragenter={drag} ondragover={drag} ondrop={drag} />

<div class="page">
  <Sky />
  <div class="safe">
  {#if paired === false}
    <PhoneCode onpaired={() => ((paired = null), listenLoop())} />
  {:else if paired && view}
    <Header name={view.computer} {status} {online} />
    <Flight
      bind:this={flight}
      take={mouse ? txt.clickToSave : txt.tapToSave}
      oncancel={(id) => attempt(remote.stop(id))}
      onreveal={take}
      onrefuse={refuse}
      onbusy={(yes) => (flying = yes)}
      {covered}
    >
      {#snippet idle({ dragging }: { dragging: boolean })}
        <Zone {dragging}>
          {#if dragging}
            <strong>{txt.release}</strong>
          {:else if taking}
            <strong>{taking.active ? txt.saving(percent) : txt.accept}</strong>
            <span>{txt.inDownloads}</span>
          {:else if !online}
            <strong>{txt.silent(view?.computer ?? "")}</strong>
            <span>{txt.checkOpen}<br />{txt.checkWifi}</span>
          {:else if view?.busy}
            <strong>{txt.moment}</strong>
            <span>{txt.soon}<br />{txt.soonEnd}</span>
          {:else}
            <Plus label={mouse ? txt.clickToSend : txt.tapToSend} hint={mouse ? txt.orDrop : txt.whatToSend} onclick={() => picker?.click()} />
            {#if saved}
              <button class="link again" onclick={() => ((saved = false), attempt(remote.again()))}>{txt.notReceived}</button>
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
    <input bind:this={picker} type="file" multiple hidden onchange={picked} />
  {/if}
  {#if notice}<p class="notice" role="alert">{notice}</p>{/if}
  </div>
</div>

<style>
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

  /* Ordinateur, tablette ou téléphone à l'horizontale : tout tient à l'écran. */
  :global(.fitted),
  :global(.fitted body),
  :global(.fitted #app) {
    overflow: hidden;
  }

  :global(.fitted) .page {
    height: 100%;
    min-height: 0;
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
