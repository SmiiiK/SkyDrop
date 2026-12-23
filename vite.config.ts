import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5178, strictPort: true, host: "127.0.0.1" },
  build: { target: "es2022", modulePreload: false },
});
