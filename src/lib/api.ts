import { invoke } from "@tauri-apps/api/core";

export type Transfer = {
  id: number;
  direction: "send" | "receive";
  phase: "queued" | "preparing" | "active" | "verifying" | "done" | "failed";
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

export const api = {
  snapshot: () => invoke<Snapshot>("snapshot"),
  transfers: () => invoke<Transfer[]>("transfers"),
  pair: (target: string, code: string) => invoke<void>("pair", { target, code }),
  forget: () => invoke<void>("forget"),
  newCode: () => invoke<void>("new_code"),
  setAddress: (address: string) => invoke<void>("set_address", { address }),
  cancel: (id: number) => invoke<void>("cancel", { id }),
  reveal: (id: number) => invoke<void>("reveal", { id }),
};

const number = new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 1 });

export function size(bytes: number): string {
  const units = ["o", "Ko", "Mo", "Go", "To"];
  let i = 0;
  while (bytes >= 1000 && i < units.length - 1) {
    bytes /= 1000;
    i++;
  }
  return `${number.format(bytes >= 100 || i < 2 ? Math.round(bytes) : bytes)} ${units[i]}`;
}

export const ratio = (t: Transfer) =>
  t.total > 0 ? Math.min(1, t.done / t.total) : t.phase === "verifying" || t.phase === "done" ? 1 : 0;
