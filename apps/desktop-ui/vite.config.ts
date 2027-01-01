import { svelte } from "@sveltejs/vite-plugin-svelte";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

/** The font only goes along where it is needed. Tauri names the system it builds for. */
const windows = (process.env["TAURI_ENV_PLATFORM"] ?? process.platform).startsWith("win");

export default defineConfig({
  plugins: [svelte()],
  resolve: { alias: { "#font.css": fileURLToPath(new URL(`./src/fonts/${windows ? "windows" : "none"}.css`, import.meta.url)) } },
  build: { target: ["safari16", "chrome120"], modulePreload: false, assetsInlineLimit: 0 },
});
