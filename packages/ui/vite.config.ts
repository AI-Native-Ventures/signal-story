import path from "node:path";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { GALLERY_PORT } from "./test/gallery-port.ts";

// The gallery serves one story per URL (`/#<story id>`). Nothing from the network: fonts are local files.
export default defineConfig({
  root: path.resolve(import.meta.dirname, "gallery"),
  plugins: [react()],
  server: { host: "127.0.0.1", port: GALLERY_PORT, strictPort: true },
  preview: { host: "127.0.0.1", port: GALLERY_PORT, strictPort: true },
});
