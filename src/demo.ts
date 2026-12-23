import { mount } from "svelte";
import Demo from "./Demo.svelte";
import { speak } from "./lib/lang";
import "./app.css";

// « /demo.html?en » montre l'anglais.
speak(location.search === "?en" ? "en" : "fr");
mount(Demo, { target: document.getElementById("app")! });
