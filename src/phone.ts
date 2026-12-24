import { mount } from "svelte";
import { fit } from "./lib/fit";
import { speak } from "./lib/lang";
import Phone from "./Phone.svelte";
import "./app.css";

speak(navigator.language);
const target = document.getElementById("app")!;

// Un téléphone tenu droit garde 400 de large, comme la fenêtre de l'app. Tous
// les autres écrans sont mis à l'échelle ici.
const viewport = document.querySelector<HTMLMetaElement>("meta[name=viewport]")!;
const narrow = viewport.content;
const upright = matchMedia("(orientation: portrait)");
const phone = matchMedia("(pointer: coarse)").matches && Math.min(screen.width, screen.height) < 600;

/** Encoche et barres, telles que le navigateur les annonce. */
function insets() {
  const s = getComputedStyle(probe);
  const [top, right, bottom, left] = [s.paddingTop, s.paddingRight, s.paddingBottom, s.paddingLeft].map(parseFloat);
  return { top, right, bottom, left };
}
const probe = document.body.appendChild(document.createElement("i"));
probe.style.cssText =
  "position:fixed;visibility:hidden;padding:env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left)";

let width = 0;
function place() {
  const fitted = !(phone && upright.matches);
  const wanted = fitted ? "width=device-width, initial-scale=1, viewport-fit=cover" : narrow;
  if (viewport.content !== wanted) viewport.content = wanted;
  document.documentElement.classList.toggle("fitted", fitted);
  if (!fitted) {
    target.removeAttribute("style");
    target.classList.remove("fit", "low");
  } else if (innerWidth !== width || !(document.activeElement instanceof HTMLInputElement)) {
    // Sinon c'est le clavier qui s'ouvre : rien ne doit rapetisser.
    fit(target, insets(), phone ? 1.4 : 1.25);
  }
  width = innerWidth;
}
addEventListener("resize", place);
upright.addEventListener("change", place);
place();

mount(Phone, { target });
