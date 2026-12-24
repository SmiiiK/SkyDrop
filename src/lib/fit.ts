// Tout est dessiné pour une fenêtre de 400 sur 540. Sur un autre écran, on
// agrandit ou on réduit l'ensemble, puis la scène occupe la place qui reste.

export type Insets = { top: number; right: number; bottom: number; left: number };

/** Assez bas et large : le nom passe dans un coin, la liaison sur deux colonnes. */
const LOW = { width: 640, height: 460 };
const TALL = { width: 400, height: 540 };

export function fit(app: HTMLElement, { top, right, bottom, left }: Insets, most: number) {
  // La même marge des deux côtés : la scène reste au milieu de l'écran.
  const side = Math.max(left, right);
  const [w, h] = [innerWidth - 2 * side, innerHeight - top - bottom];
  // Pendant une rotation, l'écran n'a parfois plus aucune taille.
  if (w < 40 || h < 40) return;
  const low = h < 500 && w > h * 1.2;
  const need = low ? LOW : TALL;
  const z = Math.min(w / need.width, h / need.height, most);
  const px = (v: number) => `${v / z}px`;
  app.classList.add("fit");
  app.classList.toggle("low", low);
  const { style } = app;
  style.transformOrigin = "0 0";
  style.transform = `scale(${z})`;
  style.width = px(innerWidth);
  style.height = px(innerHeight);
  style.setProperty("--top", px(top));
  style.setProperty("--bottom", px(bottom));
  style.setProperty("--side", px(side));
}
