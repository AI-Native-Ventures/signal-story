import { readFile } from "node:fs/promises";
import path from "node:path";
import react from "@vitejs/plugin-react";
import { defaultClientConditions, defineConfig, type Plugin } from "vite";

// The client portal: the app (index.html) and the screen harness (harness/index.html) are two entries of one Vite root.
// No Tailwind and no Colony CSS: an empty inline PostCSS config. Port 5643 is this app's alone (harness at /harness/).
// The "ss-client" condition makes @signal-story/i18n load only the ss-client string files, so no admin string is in a
// portal bundle (packages/i18n/package.json `imports`).
export const CLIENT_PORTAL_PORT = 5643;

/**
 * Dev server only: serves the sample pictures of the boards at /ui-refs/fixtures/images/<name>.webp, so a fixture can name
 * a picture by a plain web address (the root of this app is portals/client, which holds no pictures). Only the files of
 * that one folder, by a plain file name. Never part of a build.
 */
function fixtureImages(): Plugin {
  const dir = path.resolve(
    import.meta.dirname,
    "../../ui-refs/fixtures/images",
  );
  return {
    name: "ss-fixture-images",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use(
        "/ui-refs/fixtures/images",
        (request, response, next) => {
          const name =
            (request.url ?? "").split("?", 1)[0]?.replace(/^\//, "") ?? "";
          if (!/^[a-z0-9-]+\.webp$/.test(name)) return next();
          readFile(path.join(dir, name)).then(
            (bytes) => {
              response.setHeader("Content-Type", "image/webp");
              response.end(bytes);
            },
            () => next(),
          );
        },
      );
    },
  };
}

export default defineConfig({
  root: import.meta.dirname,
  plugins: [react(), fixtureImages()],
  resolve: { conditions: ["ss-client", ...defaultClientConditions] },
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
