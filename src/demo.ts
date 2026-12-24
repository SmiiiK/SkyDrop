import { mount } from "svelte";
import Demo from "./Demo.svelte";
import { speak } from "./lib/lang";
import { settle } from "./lib/mobile";
import "./app.css";

// « /demo.html?en » montre l'anglais, et « ?tactile » l'app Android en plein écran.
const asked = new URLSearchParams(location.search);
const [target, touch] = [document.getElementById("app")!, asked.has("tactile")];
speak(asked.has("en") ? "en" : "fr");
if (touch) settle(target);
mount(Demo, { target, props: { touch } });
