import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  build: { target: ["safari16", "chrome120"], modulePreload: false, assetsInlineLimit: 0 },
});
