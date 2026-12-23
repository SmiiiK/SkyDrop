import { mount } from "svelte";
import App from "./App.svelte";
import { api } from "./lib/api";
import { speak } from "./lib/lang";
import "./app.css";

speak(await api.language());
mount(App, { target: document.getElementById("app")! });
