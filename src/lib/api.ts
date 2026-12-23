import { invoke } from "@tauri-apps/api/core";
import type { Note, Transfer } from "./transfer";

export type Device = {
  id: string;
  name: string;
  phone: boolean;
  online: boolean;
  /** L'autre ordinateur a oublié cette liaison. */
  refused: boolean;
};

export type Snapshot = {
  name: string;
  addresses: string[];
  /** Adresses à ouvrir sur un téléphone. */
  web: string[];
  devices: Device[];
  /** L'appareil à qui on envoie. */
  selected: string | null;
  full: boolean;
  /** L'appareil avec qui un transfert est en cours. */
  busy: string | null;
  pairing: boolean;
  nearby: { id: string; name: string }[];
  code: string | null;
};

export const api = {
  language: () => invoke<string>("language"),
  snapshot: () => invoke<Snapshot>("snapshot"),
  transfers: () => invoke<Transfer[]>("transfers"),
  pair: (target: string, code: string) => invoke<void>("pair", { target, code }),
  pairing: (open: boolean) => invoke<void>("pairing", { open }),
  select: (id: string) => invoke<void>("select", { id }),
  forget: (id: string) => invoke<void>("forget", { id }),
  setAddress: (id: string, address: string) => invoke<void>("set_address", { id, address }),
  /** Envoie ce qui vient d'être lâché à l'appareil choisi. */
  sendDropped: () => invoke<void>("send_dropped"),
  cancel: (id: number) => invoke<void>("cancel", { id }),
  note: () => invoke<Note | null>("note"),
  sendClipboard: () => invoke<void>("send_clipboard"),
  copyNote: (id: number) => invoke<void>("copy_note", { id }),
  dropNote: (id: number) => invoke<void>("drop_note", { id }),
  reveal: (id: number) => invoke<void>("reveal", { id }),
};
