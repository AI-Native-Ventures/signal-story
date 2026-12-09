import path from "node:path";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The client portal: the app (index.html) and the screen harness (harness/index.html) are two entries of one Vite root.
// No Tailwind and no Colony CSS: an empty inline PostCSS config. Port 5643 is this app's alone (harness at /harness/).
export const CLIENT_PORTAL_PORT = 5643;

export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  css: { postcss: { plugins: [] } },
  server: { host: "127.0.0.1", port: CLIENT_PORTAL_PORT, strictPort: true },
  preview: { host: "127.0.0.1", port: CLIENT_PORTAL_PORT, strictPort: true },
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
