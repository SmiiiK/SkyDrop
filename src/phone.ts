import { mount } from "svelte";
import { speak } from "./lib/lang";
import Phone from "./Phone.svelte";
import "./app.css";

speak(navigator.language);
mount(Phone, { target: document.getElementById("app")! });
