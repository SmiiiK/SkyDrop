// L'app Android : la place que le système laisse, le clavier, le bouton Retour.
import { fit } from "./fit";

type Screen = { insets(): string };

declare global {
  interface Window {
    SkyDropScreen?: Screen;
    skydropInsets?: (all: number[]) => void;
    skydropBack?: () => boolean;
  }
}

export function settle(app: HTMLElement) {
  document.documentElement.classList.add("mobile");
  let [top, right, bottom, left, keyboard] = [0, 0, 0, 0, 0];

  const place = () => {
    fit(app, { top, right, bottom, left }, 1.4);
    lift();
  };
  /** Le clavier ne réduit rien : on remonte, si possible jusqu'à voir tout le bloc. */
  const lift = () => {
    const field = document.activeElement;
    app.style.top = "0";
    if (keyboard <= bottom || !(field instanceof HTMLInputElement)) return;
    const seen = innerHeight - keyboard;
    const at = field.getBoundingClientRect();
    const block = (field.closest("section") ?? field).getBoundingClientRect();
    const need = Math.max(at.bottom + 16 - seen, Math.min(block.bottom + 10 - seen, at.top - top - 16));
    if (need > 0) app.style.top = `${-need}px`;
  };

  window.skydropInsets = (all) => {
    [top, right, bottom, left, keyboard] = all;
    place();
  };
  addEventListener("resize", place);
  document.addEventListener("focusin", lift);
  document.addEventListener("focusout", lift);
  window.skydropInsets(JSON.parse(window.SkyDropScreen?.insets() ?? "[0,0,0,0,0]"));
}
