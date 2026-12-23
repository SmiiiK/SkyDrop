import { invoke } from "@tauri-apps/api/core";

export type Transfer = {
  id: number;
  direction: "send" | "receive";
  phase: "queued" | "preparing" | "active" | "waiting" | "verifying" | "done" | "failed";
  label: string;
  items: number;
  done: number;
  total: number;
  speed: number;
  error: string | null;
  cancelled: boolean;
  skipped: number;
};

export type Snapshot = {
  name: string;
  addresses: string[];
  peer: { name: string; online: boolean; refused: boolean } | null;
  nearby: { id: string; name: string }[];
  code: string | null;
};

/** Un texte reçu, dont la page ne connaît que le début. */
/** Un texte reçu. Son contenu ne vient jamais dans la fenêtre : il peut être secret. */
export type Note = { id: number };

export const api = {
  snapshot: () => invoke<Snapshot>("snapshot"),
  transfers: () => invoke<Transfer[]>("transfers"),
  pair: (target: string, code: string) => invoke<void>("pair", { target, code }),
  forget: () => invoke<void>("forget"),
  newCode: () => invoke<void>("new_code"),
  setAddress: (address: string) => invoke<void>("set_address", { address }),
  cancel: (id: number) => invoke<void>("cancel", { id }),
  note: () => invoke<Note | null>("note"),
  sendClipboard: () => invoke<void>("send_clipboard"),
  copyNote: (id: number) => invoke<void>("copy_note", { id }),
  dropNote: (id: number) => invoke<void>("drop_note", { id }),
  reveal: (id: number) => invoke<void>("reveal", { id }),
};

const number = new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 1 });

/** En mégabits par seconde, comme Speedtest : 1 octet = 8 bits. */
export function speed(bytesPerSecond: number): string {
  const mbps = (bytesPerSecond * 8) / 1e6;
  return `${number.format(mbps >= 100 ? Math.round(mbps) : mbps)} Mbps`;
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
