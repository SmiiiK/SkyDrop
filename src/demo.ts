import { mount } from "svelte";
import Demo from "./Demo.svelte";
import "./app.css";

mount(Demo, { target: document.getElementById("app")! });
