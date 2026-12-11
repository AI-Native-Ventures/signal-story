import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { answerOf, routesOf, startPortalFixtures } from "./server.mjs";

const ON = { SS_FIXTURES: "1" };
const here = path.dirname(fileURLToPath(import.meta.url));

const CALLS = {
  // The view model (what the harness draws): never served.
  rows: [{ id: "c1", name: "Corner Bakery" }],
  "GET /api/ss/team/me": { id: "e1", name: "Nandi P.", status: "active", nextStep: "active", language: "en" },
  "GET /api/ss/team/calls?tab=done": { total: 9, rows: [] },
  "POST /api/ss/team/auth/verify": { $status: 401, $body: { error: "wrong_code" } },
  "POST /api/ss/team/auth/code": { $status: 429, $body: { error: "too_soon", retryAfterSeconds: 30 } },
};

/** A throwaway fixtures folder with one board, Calls.json. */
async function withServer(run, fixture = CALLS) {
  const root = mkdtempSync(path.join(tmpdir(), "ss-portal-fixtures-"));
  writeFileSync(path.join(root, "Calls.json"), JSON.stringify(fixture));
  const server = await startPortalFixtures({ board: "Calls", env: ON, root });
  try {
    await run(server.url);
  } finally {
    await server.close();
    rmSync(root, { recursive: true, force: true });
  }
}

test("it refuses to start unless SS_FIXTURES=1", async () => {
  for (const env of [{}, { SS_FIXTURES: "0" }, { SS_FIXTURES: "true" }, { SS_FIXTURES: "" }]) {
    await assert.rejects(startPortalFixtures({ board: "Calls", env }), /SS_FIXTURES=1/, JSON.stringify(env));
  }
});

test("run by hand without SS_FIXTURES=1 it exits with status 1 and says SS_FIXTURES=1 is required", () => {
  const env = { ...process.env };
  delete env.SS_FIXTURES;
  const run = spawnSync(process.execPath, [path.join(here, "server.mjs"), "Calls"], { env, encoding: "utf8", timeout: 20_000 });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /SS_FIXTURES=1 is required/);
});

test("it refuses a board name that is not a plain name, or has no fixture file", async () => {
  for (const board of ["", "../Calls", "entrepreneur/Calls", "Calls.json", "Ca lls", undefined, 3]) {
    await assert.rejects(startPortalFixtures({ board, env: ON }), /Not a board name/, String(board));
  }
  await assert.rejects(startPortalFixtures({ board: "NoSuchBoardAnywhere", env: ON }), /ENOENT/);
});

test("it binds 127.0.0.1 on a free port", async () => {
  await withServer(async (url) => {
    assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);
  });
});

test("a key in the file answers 200 with its value, the query is part of the key", async () => {
  await withServer(async (url) => {
    const me = await fetch(`${url}/api/ss/team/me`);
    assert.equal(me.status, 200);
    assert.deepEqual(await me.json(), CALLS["GET /api/ss/team/me"]);
    assert.equal(me.headers.get("cache-control"), "no-store");
    const done = await fetch(`${url}/api/ss/team/calls?tab=done`);
    assert.deepEqual(await done.json(), { total: 9, rows: [] });
  });
});

test("an unknown key answers 404 no_fixture: another query, another method, another path, outside /api/ss/team", async () => {
  await withServer(async (url) => {
    for (const [method, target] of [
      ["GET", "/api/ss/team/calls"],
      ["GET", "/api/ss/team/calls?tab=todo"],
      ["POST", "/api/ss/team/me"],
      ["GET", "/api/ss/team/nothing"],
      ["GET", "/api/ss/me"],
      ["GET", "/"],
    ]) {
      const response = await fetch(`${url}${target}`, { method });
      assert.equal(response.status, 404, `${method} ${target}`);
      assert.equal((await response.json()).error, "no_fixture", `${method} ${target}`);
    }
  });
});

test("the view model keys of the file are never served", async () => {
  await withServer(async (url) => {
    const response = await fetch(`${url}/api/ss/team/rows`);
    assert.equal(response.status, 404);
    assert.equal((await response.json()).error, "no_fixture");
  });
});

test("a $status value answers that status with its $body (401 wrong_code, 429 retryAfterSeconds)", async () => {
  await withServer(async (url) => {
    const wrong = await fetch(`${url}/api/ss/team/auth/verify`, { method: "POST", body: JSON.stringify({ code: "1" }) });
    assert.equal(wrong.status, 401);
    assert.deepEqual(await wrong.json(), { error: "wrong_code" });
    const soon = await fetch(`${url}/api/ss/team/auth/code`, { method: "POST" });
    assert.equal(soon.status, 429);
    assert.deepEqual(await soon.json(), { error: "too_soon", retryAfterSeconds: 30 });
  });
});

test("a body bigger than 16 KB is refused with 413, also a large one that arrives in many chunks", async () => {
  await withServer(async (url) => {
    const small = await fetch(`${url}/api/ss/team/auth/verify`, { method: "POST", body: "x".repeat(20 * 1024) });
    assert.equal(small.status, 413);
    // 6 MB streamed in 64 KB chunks, three times: the 413 must always arrive whole, never a reset socket.
    const chunk = new Uint8Array(64 * 1024).fill(120);
    for (let round = 0; round < 3; round += 1) {
      let sent = 0;
      const body = new ReadableStream({
        pull(controller) {
          if (sent >= 96) controller.close();
          else {
            sent += 1;
            controller.enqueue(chunk);
          }
        },
      });
      const big = await fetch(`${url}/api/ss/team/auth/verify`, { method: "POST", body, duplex: "half" });
      assert.equal(big.status, 413, `round ${round}`);
      assert.equal((await big.json()).error, "too_large");
    }
  });
});

test("routesOf keeps only METHOD /path keys; answerOf reads a plain value as a 200", () => {
  assert.deepEqual([...routesOf(CALLS).keys()].sort(), [
    "GET /api/ss/team/calls?tab=done",
    "GET /api/ss/team/me",
    "POST /api/ss/team/auth/code",
    "POST /api/ss/team/auth/verify",
  ]);
  assert.deepEqual(answerOf({ status: "active" }), { status: 200, body: { status: "active" } });
  assert.deepEqual(answerOf([1]), { status: 200, body: [1] });
  assert.deepEqual(answerOf({ $status: 204 }), { status: 204, body: null });
});

test("a fixture file that is not a JSON object is refused", async () => {
  const root = mkdtempSync(path.join(tmpdir(), "ss-portal-fixtures-"));
  try {
    writeFileSync(path.join(root, "Calls.json"), "[1]");
    await assert.rejects(startPortalFixtures({ board: "Calls", env: ON, root }), /must be a JSON object/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
