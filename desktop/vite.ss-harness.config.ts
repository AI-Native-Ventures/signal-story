import path from "node:path";
import react from "@vitejs/plugin-react";
import { defaultClientConditions, defineConfig } from "vite";

// The Signal Story screen harness (ss-harness.html): a separate Vite entry from Colony's app. No TanStack router
// plugin, no Tailwind (an empty inline PostCSS config stops Vite reading desktop/postcss.config.js), no Colony CSS.
// Port 5611 is this harness's alone. The "ss-admin" condition makes @signal-story/i18n load only the ss-admin string
// files, so no client portal string is in this bundle (packages/i18n/package.json `imports`).
export const SS_HARNESS_PORT = 5611;

export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  resolve: { conditions: ["ss-admin", ...defaultClientConditions] },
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
