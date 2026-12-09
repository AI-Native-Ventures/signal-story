import path from "node:path";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The Signal Story screen harness (ss-harness.html): a separate Vite entry from Colony's app. No TanStack router
// plugin, no Tailwind (an empty inline PostCSS config stops Vite reading desktop/postcss.config.js), no Colony CSS.
// Port 5611 is this harness's alone.
export const SS_HARNESS_PORT = 5611;

export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  css: { postcss: { plugins: [] } },
  server: { host: "127.0.0.1", port: SS_HARNESS_PORT, strictPort: true },
  preview: { host: "127.0.0.1", port: SS_HARNESS_PORT, strictPort: true },
  build: {
    outDir: path.resolve(import.meta.dirname, "dist-ss-harness"),
    rollupOptions: {
      input: path.resolve(import.meta.dirname, "ss-harness.html"),
    },
  },
});
