import { resolve } from "node:path";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  build: {
    outDir: "dist/emulator-spike",
    emptyOutDir: true,
    rollupOptions: {
      input: { spike: resolve(import.meta.dirname, "emulator-spike.html") },
    },
  },
  worker: { format: "es" },
  server: { fs: { allow: [resolve(import.meta.dirname, ".."), resolve(import.meta.dirname)] } },
});
