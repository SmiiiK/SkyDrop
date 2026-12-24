import { mount } from "svelte";
import App from "./App.svelte";
import { android, api } from "./lib/api";
import { speak } from "./lib/lang";
import { settle } from "./lib/mobile";
import "./app.css";

speak(await api.language());
const target = document.getElementById("app")!;
if (android) settle(target);
mount(App, { target });
