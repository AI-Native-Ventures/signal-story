// A stand-in for the relay's /api/ss/* routes, for the app screen checks.
//
//   startFixtureServer({ board: "admin/SignIn" }) -> { url, close }
//
// It answers from ui-refs/fixtures/<surface>/<Board>.json (the board's own sample data), so the real app, launched with
// SS_API_BASE set to `url`, draws a board without a relay, a database or any mail. It is a test tool and says so:
//
// * It refuses to start unless SS_FIXTURES=1, so nothing can run it by accident or leave one behind a real build.
// * It binds 127.0.0.1 only, on a free port.
// * It accepts any NIP-98 signature (it reads the header and the event's `u` and `method` tags, it does not verify the
//   signature): there is no key to check against. The relay's own checks are proven against the relay.
// * Which side of sign-in the app sees follows the board: the sign-in boards (admin/SignIn, SignInSent, SignInExpired)
//   are signed out, every other board is signed in as the fixture admin.
//
// Routes: GET /api/ss/me, GET /api/ss/computers/this (404 on the first-run boards, like a device with no row),
// GET /api/ss/home (the admin/Main board only: Home's data), GET /api/ss/fixture (the board's data), POST /api/ss/auth/link,
// POST /api/ss/auth/exchange. Anything else under /api/ss is 404 `not_in_fixture`, so a screen that asks for more
// than its board shows fails loudly rather than silently getting nothing.

import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const FIXTURES_ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../ui-refs/fixtures",
);
const BOARD_SHAPE = /^[a-z]+\/[A-Za-z0-9]+$/;
const MAX_BODY_BYTES = 16 * 1024;
const SIGN_IN_BOARD = /^admin\/SignIn/;

/** The admin every signed-in board is drawn as (the test admin of the relay's own test support). */
const FIXTURE_ADMIN = {
  id: "00000000-0000-4000-8000-0000000000ad",
  email: "ada@example.test",
  name: "Ada",
  cell: null,
  photoMediaId: null,
  role: "everything",
  status: "active",
  notify: {},
  permissions: [],
};

/**
 * The computer row this computer has on every signed-in board except the first-run ones, so none of them lands on
 * first run. It is the shape the relay's computer list gives that computer (`computer_view` in
 * crates/buzz-relay/src/ss/computers.rs), and `GET /api/ss/computers/this` returns it.
 */
const FIXTURE_COMPUTER = {
  id: "00000000-0000-4000-8000-0000000000c1",
  name: "Fixture Mac",
  platform: "macos",
  appVersion: "0.1.0",
  buildsFolder: "",
  buildsFolderBytes: 0,
  lastHeartbeatAt: "2026-01-01T00:00:00Z",
  linkedAt: "2026-01-01T00:00:00Z",
  online: true,
  role: "standing_by",
  agents: [],
  ai: null,
  thisComputer: true,
  jobsWaiting: 0,
};

/** The boards drawn before this device has a computer row: the relay answers 404 not_found there. */
const NO_COMPUTER_BOARD = /^admin\/FirstRun/;

const CORS = {
  "access-control-allow-origin": "*",
  "access-control-allow-methods": "GET, POST, PATCH, OPTIONS",
  "access-control-allow-headers": "authorization, content-type",
  "access-control-max-age": "600",
};

function send(response, status, body) {
  const text = JSON.stringify(body);
  response.writeHead(status, {
    ...CORS,
    "content-type": "application/json",
    "cache-control": "no-store",
  });
  response.end(text);
}

function fail(response, status, error, message) {
  send(response, status, { error, message });
}

/** The NIP-98 header's event, or null. Reads it and checks the shape the relay checks; never the signature. */
export function readNip98(header, { method, url }) {
  if (typeof header !== "string" || !header.startsWith("Nostr ")) return null;
  let event;
  try {
    event = JSON.parse(Buffer.from(header.slice(6), "base64").toString("utf8"));
  } catch {
    return null;
  }
  if (
    event?.kind !== 27235 ||
    !/^[0-9a-f]{64}$/.test(String(event.pubkey)) ||
    !Array.isArray(event.tags)
  ) {
    return null;
  }
  const tag = (name) => event.tags.find((t) => t?.[0] === name)?.[1];
  if (tag("method") !== method) return null;
  if (typeof tag("u") !== "string" || !tag("u").endsWith(url)) return null;
  return event;
}

async function readBody(request) {
  const chunks = [];
  let size = 0;
  for await (const chunk of request) {
    size += chunk.length;
    if (size > MAX_BODY_BYTES) throw new Error("too large");
    chunks.push(chunk);
  }
  const text = Buffer.concat(chunks).toString("utf8");
  return text === "" ? null : JSON.parse(text);
}

/**
 * Start the fixture server for one board.
 * @param {{ board: string, env?: Record<string, string | undefined> }} options
 * @returns {Promise<{ url: string, close: () => Promise<void> }>}
 */
export async function startFixtureServer({ board, env = process.env }) {
  if (env.SS_FIXTURES !== "1") {
    throw new Error(
      "The fixture server is a test tool: set SS_FIXTURES=1 to start it.",
    );
  }
  if (typeof board !== "string" || !BOARD_SHAPE.test(board)) {
    throw new Error(`Not a board name: ${JSON.stringify(board)}`);
  }
  const fixture = JSON.parse(
    await readFile(path.join(FIXTURES_ROOT, `${board}.json`), "utf8"),
  );
  const signedOut = SIGN_IN_BOARD.test(board);

  const server = createServer(async (request, response) => {
    try {
      const url = new URL(request.url ?? "/", "http://127.0.0.1");
      const method = request.method ?? "GET";
      if (method === "OPTIONS") {
        response.writeHead(204, CORS);
        response.end();
        return;
      }
      if (!url.pathname.startsWith("/api/ss/")) {
        fail(response, 404, "not_found", "Not found.");
        return;
      }
      const target = `${url.pathname}${url.search}`;
      const signed = readNip98(request.headers.authorization, {
        method,
        url: target,
      });

      if (method === "GET" && url.pathname === "/api/ss/fixture") {
        send(response, 200, { board, vm: fixture });
        return;
      }
      if (method === "GET" && url.pathname === "/api/ss/me") {
        if (!signed || signedOut) {
          fail(response, 401, "not_signed_in", "Sign in to continue.");
          return;
        }
        send(response, 200, FIXTURE_ADMIN);
        return;
      }
      if (
        method === "GET" &&
        url.pathname === "/api/ss/home" &&
        board === "admin/Main"
      ) {
        if (!signed || signedOut) {
          fail(response, 401, "not_signed_in", "Sign in to continue.");
          return;
        }
        send(response, 200, fixture);
        return;
      }
      if (method === "GET" && url.pathname === "/api/ss/computers/this") {
        if (!signed || signedOut) {
          fail(response, 401, "not_signed_in", "Sign in to continue.");
          return;
        }
        if (NO_COMPUTER_BOARD.test(board)) {
          // The relay's ApiError::not_found.
          fail(response, 404, "not_found", "There is nothing there.");
          return;
        }
        send(response, 200, FIXTURE_COMPUTER);
        return;
      }
      if (method === "POST" && url.pathname === "/api/ss/auth/link") {
        const body = await readBody(request).catch(() => null);
        if (!body || typeof body.email !== "string") {
          fail(
            response,
            400,
            "bad_request",
            "That request was not understood.",
          );
          return;
        }
        send(response, 202, {
          status: "link_requested",
          retryAfterSeconds: 30,
        });
        return;
      }
      if (method === "POST" && url.pathname === "/api/ss/auth/exchange") {
        // The fixture has no link that can be spent: every token is a used or expired one.
        fail(
          response,
          401,
          "link_used_or_expired",
          "This link was already used or has expired. Ask for a new one.",
        );
        return;
      }
      fail(
        response,
        404,
        "not_in_fixture",
        `The ${board} fixture has no ${method} ${url.pathname}.`,
      );
    } catch {
      fail(response, 500, "internal", "Something went wrong.");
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

// `SS_FIXTURES=1 node tools/fixture-server/server.mjs admin/SignIn` starts one by hand and prints where it is.
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const board = process.argv[2];
  startFixtureServer({ board })
    .then(({ url }) => console.log(`fixture server for ${board}: ${url}`))
    .catch((error) => {
      console.error(error instanceof Error ? error.message : error);
      process.exit(1);
    });
}
