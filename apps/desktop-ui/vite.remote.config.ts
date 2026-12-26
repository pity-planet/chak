import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

/** The phone app: its own page, sharing the parts and colours of the desktop. */
export default defineConfig({
  root: "remote",
  plugins: [svelte()],
  build: { outDir: "../dist-remote", emptyOutDir: true, target: ["safari16", "chrome111"], modulePreload: false, assetsInlineLimit: 0 },
});
