import { defineConfig } from "vite";

// Tauri expects a fixed dev-server port and serves the built files from ui/dist.
export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "es2022",
  },
});
