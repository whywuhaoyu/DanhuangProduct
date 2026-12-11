import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

// @ts-expect-error process is a nodejs global
const { TAURI_DEV_HOST: host, PERSONAL_PROJECT_VITE_CACHE: buildCache } = process.env;

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [vue()],
  cacheDir: buildCache,
  build: {
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("node_modules/vue") || id.includes("node_modules/@vue")) return "vue-vendor";
          if (id.includes("node_modules/@tauri-apps")) return "tauri-vendor";
          if (id.includes("node_modules/@lucide")) return "lucide-icons";
        },
      },
    },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
