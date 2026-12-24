import { invoke } from "@tauri-apps/api/core";
import type { Note, Transfer } from "./transfer";

/** La même interface sert à l’app Android, où l’on touche au lieu de glisser. */
export const android = /Android/.test(navigator.userAgent);

export type Device = {
  id: string;
  name: string;
  /** Relié par la page, dans un navigateur, et non par l’app. */
  phone: boolean;
  online: boolean;
  /** L'autre appareil a oublié cette liaison. */
  refused: boolean;
};

export type Snapshot = {
  name: string;
  addresses: string[];
  /** Adresses à ouvrir dans un navigateur. */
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

/** Arrivé par le menu Partager d'Android, et pas encore envoyé. */
export type Shared = { items: number; name: string | null; text: boolean };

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
  /** Sur Android : choisir des fichiers, qui partent aussitôt. */
  pick: () => invoke<void>("pick"),
  shared: () => (android ? invoke<Shared | null>("shared") : Promise.resolve(null)),
  sendShared: (to: string) => invoke<void>("send_shared", { to }),
  dropShared: () => invoke<void>("drop_shared"),
  cancel: (id: number) => invoke<void>("cancel", { id }),
  note: () => invoke<Note | null>("note"),
  sendClipboard: () => invoke<void>("send_clipboard"),
  copyNote: (id: number) => invoke<void>("copy_note", { id }),
  dropNote: (id: number) => invoke<void>("drop_note", { id }),
  reveal: (id: number) => invoke<void>("reveal", { id }),
};
