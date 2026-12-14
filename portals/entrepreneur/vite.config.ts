import path from "node:path";
import react from "@vitejs/plugin-react";
import { defaultClientConditions, defineConfig } from "vite";

// The entrepreneur portal: the app (index.html) and the screen harness (harness/index.html) are two entries of one Vite
// root. No Tailwind and no Colony CSS: an empty inline PostCSS config. Port 5644 is this app's alone (harness at
// /harness/). The "ss-entrepreneur" condition makes @signal-story/i18n load only the ss-entrepreneur string files, so no
// admin or client string is in the portal bundle (packages/i18n/package.json `imports`).
export const ENTREPRENEUR_PORTAL_PORT = 5644;

export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  resolve: { conditions: ["ss-entrepreneur", ...defaultClientConditions] },
  css: { postcss: { plugins: [] } },
  server: { host: "127.0.0.1", port: ENTREPRENEUR_PORTAL_PORT, strictPort: true },
  preview: { host: "127.0.0.1", port: ENTREPRENEUR_PORTAL_PORT, strictPort: true },
  build: {
    outDir: path.resolve(import.meta.dirname, "dist"),
    rollupOptions: {
      input: {
        app: path.resolve(import.meta.dirname, "index.html"),
        harness: path.resolve(import.meta.dirname, "harness/index.html"),
      },
    },
  },
});
