import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// The window is served from desktop/ui; Tauri loads the built files from ui/dist.
export default defineConfig({
  root: "ui",
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "es2022",
    sourcemap: false,
    // The licence texts are one lazy chunk, loaded only when the About list is opened.
    chunkSizeWarningLimit: 1000,
  },
});
