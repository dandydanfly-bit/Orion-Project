import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const __dirname = dirname(fileURLToPath(import.meta.url));
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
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
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    target: process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome105" : "safari13",
    minify: !process.env.TAURI_ENV_DEBUG ? "esbuild" : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    rollupOptions: {
      input: {
        hello: resolve(__dirname, "src/windows/hello/index.html"),
        "status-dot": resolve(__dirname, "src/windows/status-dot/index.html"),
        pill: resolve(__dirname, "src/windows/pill/index.html"),
        settings: resolve(__dirname, "src/windows/settings/index.html"),
        "ai-cursor": resolve(__dirname, "src/windows/ai-cursor/index.html"),
        toast: resolve(__dirname, "src/windows/toast/index.html"),
        onboarding: resolve(__dirname, "src/windows/onboarding/index.html"),
      },
    },
  },
});
