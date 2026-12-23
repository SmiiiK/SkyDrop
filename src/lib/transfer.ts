// Ce qui est commun à la fenêtre de l'ordinateur et à la page du téléphone.
import { lang, txt } from "./lang";

export type Transfer = {
  id: number;
  direction: "send" | "receive";
  phase: "queued" | "preparing" | "offered" | "active" | "waiting" | "verifying" | "done" | "failed";
  label: string;
  items: number;
  done: number;
  total: number;
  speed: number;
  error: string | null;
  cancelled: boolean;
  skipped: number;
  /** Nom de l'appareil de l'autre côté. */
  peer: string;
  /** En attente derrière un transfert avec cet appareil. */
  behind: string | null;
};

/** Un texte reçu. Son contenu ne vient jamais dans la fenêtre : il peut être secret. */
export type Note = { id: number };

export const title = (t: Transfer) => (t.items > 1 ? txt.items(t.items) : t.label);

/** En mégabits par seconde, comme Speedtest : 1 octet = 8 bits. */
export function speed(bytesPerSecond: number): string {
  const mbps = (bytesPerSecond * 8) / 1e6;
  const digits = { maximumFractionDigits: mbps >= 100 ? 0 : 1 };
  return `${mbps.toLocaleString(lang, digits)} Mbps`;
}

/** Temps restant, arrondi pour ne pas danser sous les yeux. */
export function remaining(seconds: number): string {
  if (seconds < 60) return `${Math.max(5, Math.ceil(seconds / 5) * 5)} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, "0")}`;
}

export const ratio = (t: Transfer) =>
  t.total > 0 ? Math.min(1, t.done / t.total) : t.phase === "verifying" || t.phase === "done" ? 1 : 0;
