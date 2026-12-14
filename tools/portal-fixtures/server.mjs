// A stand-in for the relay's /api/ss/team/* routes, for the entrepreneur portal's app checks.
//
//   startPortalFixtures({ board: "Calls" }) -> { url, close }
//
// It answers from ui-refs/fixtures/entrepreneur/<Board>.json, the board's own sample data, so the real portal build can
// draw a board without a relay, a database or WhatsApp. It is a test tool and says so:
//
// * It refuses to start unless SS_FIXTURES=1, so nothing can run it by accident or leave one behind a real build.
// * It binds 127.0.0.1 only, on a free port.
// * It answers nothing it was not given: a request whose key is not in the file is 404 {"error":"no_fixture"}, so a screen
//   that asks for more than its board shows fails loudly instead of silently getting nothing.
//
// The file is the board's view model (what the harness draws, see portals/entrepreneur/README.md). A board that also needs
// API answers adds route keys beside it, written "METHOD path?query":
//
//   { "GET /api/ss/team/me": { "id": "...", "nextStep": "active" },
//     "GET /api/ss/team/calls?tab=done": { "total": 9, "rows": [] },
//     "POST /api/ss/team/auth/verify": { "$status": 401, "$body": { "error": "wrong_code" } },
//     ...the view model's own keys... }
//
// A key that does not start with a method and a slash is part of the view model and is never served. A value is the JSON
// body of a 200, unless it is an object with a "$status" key: then "$status" is the status and "$body" the body (this is how
// a board draws a 401 wrong_code or a 429 retryAfterSeconds). The match is on the whole target, query included, and
// the method; a body sent with a POST, PATCH or PUT is read (up to 16 KB) and ignored.

import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const DEFAULT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../ui-refs/fixtures/entrepreneur");
const BOARD_NAME = /^[A-Za-z][A-Za-z0-9]*$/;
const ROUTE_KEY = /^(GET|POST|PUT|PATCH|DELETE) \/\S*$/;
const MAX_BODY_BYTES = 16 * 1024;

function send(response, status, body) {
  const text = JSON.stringify(body ?? null);
  response.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" });
  response.end(text);
}

/** The routes of a fixture file: its "METHOD path?query" keys, as a Map. Everything else is view model. */
export function routesOf(fixture) {
  const routes = new Map();
  for (const [key, value] of Object.entries(fixture)) if (ROUTE_KEY.test(key)) routes.set(key, value);
  return routes;
}

/** status and body of one route value: a plain value is a 200; { "$status", "$body" } is that status and body. */
export function answerOf(value) {
  if (value !== null && typeof value === "object" && !Array.isArray(value) && Object.hasOwn(value, "$status")) {
    return { status: Number(value.$status), body: value.$body ?? null };
  }
  return { status: 200, body: value };
}

/**
 * Read the whole request body and drop it; true when it was within the limit. It reads to the end even past the limit
 * instead of stopping early: stopping destroys the request's socket, and the 413 answer could then be lost on a body that
 * has not fully arrived (the caller sees a reset, not a 413). This is a local test tool on 127.0.0.1, so reading on is safe.
 */
async function drain(request) {
  let size = 0;
  for await (const chunk of request) size += chunk.length;
  return size <= MAX_BODY_BYTES;
}

/**
 * Start the fixture server for one board.
 * @param {{ board: string, env?: Record<string, string | undefined>, root?: string }} options
 *   root: the folder of the fixture files (tests pass a temporary one); default ui-refs/fixtures/entrepreneur.
 * @returns {Promise<{ url: string, close: () => Promise<void> }>}
 */
export async function startPortalFixtures({ board, env = process.env, root = DEFAULT_ROOT }) {
  if (env.SS_FIXTURES !== "1") {
    throw new Error("The portal fixture server is a test tool: SS_FIXTURES=1 is required to start it.");
  }
  if (typeof board !== "string" || !BOARD_NAME.test(board)) {
    throw new Error(`Not a board name: ${JSON.stringify(board)}`);
  }
  const fixture = JSON.parse(await readFile(path.join(root, `${board}.json`), "utf8"));
  if (fixture === null || typeof fixture !== "object" || Array.isArray(fixture)) {
    throw new Error(`${board}.json must be a JSON object`);
  }
  const routes = routesOf(fixture);

  const server = createServer(async (request, response) => {
    try {
      const url = new URL(request.url ?? "/", "http://127.0.0.1");
      const key = `${request.method ?? "GET"} ${url.pathname}${url.search}`;
      if (!(await drain(request))) {
        send(response, 413, { error: "too_large" });
        return;
      }
      if (!url.pathname.startsWith("/api/ss/team/") || !routes.has(key)) {
        send(response, 404, { error: "no_fixture", key });
        return;
      }
      const { status, body } = answerOf(routes.get(key));
      send(response, Number.isInteger(status) && status >= 200 && status <= 599 ? status : 500, body);
    } catch {
      send(response, 500, { error: "internal" });
    }
  });

  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const { port } = server.address();
  return {
    url: `http://127.0.0.1:${port}`,
    close: () =>
      new Promise((resolve) => {
        server.close(() => resolve());
        server.closeAllConnections?.();
      }),
  };
}

// `SS_FIXTURES=1 node tools/portal-fixtures/server.mjs Calls` starts one by hand and prints where it is. Without
// SS_FIXTURES=1 it prints why and exits with status 1.
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const board = process.argv[2];
  startPortalFixtures({ board: board ?? "" })
    .then(({ url }) => console.log(`portal fixtures for ${board}: ${url}`))
    .catch((error) => {
      console.error(error instanceof Error ? error.message : error);
      process.exit(1);
    });
}
