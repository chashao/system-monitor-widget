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
    // Two pages: the widget card and the settings window.
    rolldownOptions: {
      input: {
        main: "index.html",
        settings: "settings.html",
      },
    },
  },
});
