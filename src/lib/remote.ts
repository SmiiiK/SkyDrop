// Le navigateur parle à l'app qui sert la page : une page ne peut que demander.
import { lang, txt } from "./lang";
import type { Transfer } from "./transfer";

export type View = {
  version: number;
  computer: string;
  /** Autre appareil avec qui un transfert est en cours. */
  busy: string | null;
  transfer: Transfer | null;
  /** Pourquoi il a échoué, vu du téléphone. */
  error: string | null;
  /** Adresse du colis à prendre. */
  parcel: string | null;
  note: number | null;
};

type Spot = { id: number; file: number; offset: number; done: boolean };

/** L'ordinateur a répondu non, avec une phrase prête à afficher. */
export class Refusal extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

async function call(method: string, path: string, body?: BodyInit, signal?: AbortSignal): Promise<Response> {
  const r = await fetch(`/api/${path}`, { method, body, signal, headers: { "x-skydrop": lang } });
  if (!r.ok) throw new Refusal(await r.text(), r.status);
  return r;
}

const post = (path: string, value: unknown = null) => call("POST", path, JSON.stringify(value));
const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Assez petit pour réagir vite à une annulation, assez gros pour aller vite. */
const PIECE = 8 * 1024 * 1024;

export const remote = {
  pair: (code: string, kind: string) => post("relier", { code, kind }),

  async state(version: number | null, signal: AbortSignal): Promise<View> {
    return (await call("GET", `etat${version === null ? "" : `?version=${version}`}`, undefined, signal)).json();
  },

  /** Envoie des fichiers, en reprenant tout seul après une coupure. */
  async send(files: File[], started: (id: number) => void) {
    const list = files.map((f) => ({ name: f.name, size: f.size, modified: Math.max(0, f.lastModified) }));
    const announce = { key: crypto.randomUUID(), files: list };
    let spot: Spot | null = null;
    for (;;) {
      try {
        spot ??= (await (await post("envoi", announce)).json()) as Spot;
        started(spot.id);
        if (spot.done) return;
        const piece = files[spot.file].slice(spot.offset, spot.offset + PIECE);
        const where = `envoi?id=${spot.id}&fichier=${spot.file}&position=${spot.offset}`;
        spot = (await (await call("PUT", where, piece)).json()) as Spot;
      } catch (e) {
        if (e instanceof Refusal) throw e;
        // Un fichier devenu illisible ne reviendra pas : inutile d'insister.
        if (spot && !(await readable(files[spot.file]))) throw new Refusal(txt.cantRead, 0);
        // Réseau coupé : l'ordinateur dira où reprendre.
        spot = null;
        await pause(1000);
      }
    }
  },

  stop: (id: number) => post("annuler", { id }),

  /** La page se ferme : ses fichiers disparaissent avec elle. */
  leave(id: number) {
    fetch("/api/annuler", { method: "POST", keepalive: true, headers: { "x-skydrop": lang }, body: JSON.stringify({ id }) }).catch(() => {});
  },

  refuse: () => post("refuser"),
  again: () => post("encore"),
  sendText: (text: string) => call("POST", "texte", text),
  text: async (id: number) => (await call("GET", `texte?id=${id}`)).text(),
  dropText: (id: number) => post("jeter", { id }),
};

async function readable(f: File): Promise<boolean> {
  try {
    await f.slice(0, 1).arrayBuffer();
    return true;
  } catch {
    return false;
  }
}

export function kind(): string {
  const ua = navigator.userAgent;
  if (/iPhone|iPod/.test(ua)) return "iPhone";
  // Un iPad se fait passer pour un Mac, mais aucun Mac n'a d'écran tactile.
  if (/iPad/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return "iPad";
  if (/Android/.test(ua)) return /Mobile/.test(ua) ? "Android" : txt.tablet;
  const system = /Windows/.test(ua) ? "Windows" : /Macintosh/.test(ua) ? "Mac" : /CrOS/.test(ua) ? "Chromebook" : /Linux/.test(ua) ? "Linux" : null;
  return system ? txt.browserOn(system) : txt.browser;
}
