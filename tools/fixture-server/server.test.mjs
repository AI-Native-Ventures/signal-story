import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { readNip98, startFixtureServer } from "./server.mjs";

const ON = { SS_FIXTURES: "1" };
const here = path.dirname(fileURLToPath(import.meta.url));

/** A NIP-98 header the way the app builds one. The signature is junk on purpose: the server does not check it. */
function header(method, target, overrides = {}) {
  const event = {
    id: "1".repeat(64),
    pubkey: "ab".repeat(32),
    created_at: 1_800_000_000,
    kind: 27235,
    content: "",
    tags: [
      ["u", `http://127.0.0.1:9${target}`],
      ["method", method],
    ],
    sig: "f".repeat(128),
    ...overrides,
  };
  return `Nostr ${Buffer.from(JSON.stringify(event)).toString("base64")}`;
}

async function withServer(board, run) {
  const server = await startFixtureServer({ board, env: ON });
  try {
    await run(server.url);
  } finally {
    await server.close();
  }
}

test("it refuses to start unless SS_FIXTURES=1", async () => {
  for (const env of [
    {},
    { SS_FIXTURES: "0" },
    { SS_FIXTURES: "true" },
    { SS_FIXTURES: "" },
  ]) {
    await assert.rejects(
      startFixtureServer({ board: "admin/SignIn", env }),
      /SS_FIXTURES=1/,
      JSON.stringify(env),
    );
  }
});

test("it refuses a board name that is not a plain surface/Board, or has no fixture", async () => {
  for (const board of [
    "",
    "SignIn",
    "../x/SignIn",
    "admin/../SignIn",
    "admin/Sign In",
    "admin/SignIn.json",
    null,
  ]) {
    await assert.rejects(
      startFixtureServer({ board, env: ON }),
      /Not a board name/,
      String(board),
    );
  }
  await assert.rejects(
    startFixtureServer({ board: "admin/NoSuchBoard", env: ON }),
    /ENOENT/,
  );
});

test("it listens on 127.0.0.1 only, and close stops it", async () => {
  const server = await startFixtureServer({ board: "admin/SignIn", env: ON });
  assert.match(server.url, /^http:\/\/127\.0\.0\.1:\d+$/);
  const ok = await fetch(`${server.url}/api/ss/fixture`);
  assert.equal(ok.status, 200);
  await server.close();
  await assert.rejects(fetch(`${server.url}/api/ss/fixture`));
});

test("/api/ss/fixture serves the board's own fixture file", async () => {
  const expected = JSON.parse(
    readFileSync(
      path.join(here, "../../ui-refs/fixtures/admin/SignInSent.json"),
      "utf8",
    ),
  );
  await withServer("admin/SignInSent", async (url) => {
    const body = await (await fetch(`${url}/api/ss/fixture`)).json();
    assert.deepEqual(body, { board: "admin/SignInSent", vm: expected });
  });
});

test("a sign-in board is signed out, any other board is signed in as the fixture admin", async () => {
  const target = "/api/ss/me";
  await withServer("admin/SignIn", async (url) => {
    const response = await fetch(`${url}${target}`, {
      headers: { authorization: header("GET", target) },
    });
    assert.equal(response.status, 401);
    assert.equal((await response.json()).error, "not_signed_in");
  });
  await withServer("admin/Leads", async (url) => {
    const signedIn = await fetch(`${url}${target}`, {
      headers: { authorization: header("GET", target) },
    });
    assert.equal(signedIn.status, 200);
    const me = await signedIn.json();
    assert.equal(me.email, "ada@example.test");
    assert.equal(me.role, "everything");
    const unsigned = await fetch(`${url}${target}`);
    assert.equal(unsigned.status, 401);
  });
});

test("home answers the admin/Main fixture to a signed request, and is not in any other board's fixture", async () => {
  const target = "/api/ss/home";
  await withServer("admin/Main", async (url) => {
    const response = await fetch(`${url}${target}`, {
      headers: { authorization: header("GET", target) },
    });
    assert.equal(response.status, 200);
    const home = await response.json();
    assert.equal(home.firstName, "Ada");
    assert.equal(home.clients.paying, 42);
    assert.equal((await fetch(`${url}${target}`)).status, 401);
  });
  await withServer("admin/Leads", async (url) => {
    const response = await fetch(`${url}${target}`, {
      headers: { authorization: header("GET", target) },
    });
    assert.equal(response.status, 404);
  });
});

test("this computer has a computer row on a signed-in board, and no session on a sign-in board", async () => {
  const target = "/api/ss/computers/this";
  await withServer("admin/Leads", async (url) => {
    const response = await fetch(`${url}${target}`, {
      headers: { authorization: header("GET", target) },
    });
    assert.equal(response.status, 200);
    const computer = await response.json();
    assert.equal(typeof computer.id, "string");
    assert.equal(typeof computer.name, "string");
    // The relay's list row shape for this computer, and it is flagged as this computer.
    assert.equal(computer.thisComputer, true);
    for (const key of [
      "platform",
      "appVersion",
      "buildsFolder",
      "buildsFolderBytes",
      "lastHeartbeatAt",
      "linkedAt",
      "online",
      "role",
      "agents",
      "ai",
      "jobsWaiting",
    ]) {
      assert.ok(key in computer, key);
    }
    assert.equal((await fetch(`${url}${target}`)).status, 401);
  });
  // A device with no row gets the relay's 404 not_found, which the desktop gate reads as "first run".
  await withServer("admin/FirstRun", async (url) => {
    const response = await fetch(`${url}${target}`, {
      headers: { authorization: header("GET", target) },
    });
    assert.equal(response.status, 404);
    assert.equal((await response.json()).error, "not_found");
  });
  await withServer("admin/SignIn", async (url) => {
    const response = await fetch(`${url}${target}`, {
      headers: { authorization: header("GET", target) },
    });
    assert.equal(response.status, 401);
  });
});

test("it accepts any NIP-98 signature but not a header that is not a NIP-98 event for this request", async () => {
  const target = "/api/ss/me";
  await withServer("admin/Leads", async (url) => {
    const get = (authorization) =>
      fetch(`${url}${target}`, { headers: { authorization } });
    assert.equal((await get(header("GET", target))).status, 200);
    for (const bad of [
      "Bearer abc",
      "Nostr not-base64-json",
      header("POST", target),
      header("GET", "/api/ss/other"),
      header("GET", target, { kind: 1 }),
      header("GET", target, { pubkey: "xyz" }),
    ]) {
      assert.equal((await get(bad)).status, 401, bad.slice(0, 30));
    }
  });
  assert.equal(readNip98(undefined, { method: "GET", url: "/x" }), null);
});

test("the link and exchange routes answer the way the relay does for a link that cannot be spent", async () => {
  await withServer("admin/SignIn", async (url) => {
    const link = await fetch(`${url}/api/ss/auth/link`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ email: "ada@example.test" }),
    });
    assert.equal(link.status, 202);
    assert.deepEqual(await link.json(), {
      status: "link_requested",
      retryAfterSeconds: 30,
    });

    const bad = await fetch(`${url}/api/ss/auth/link`, {
      method: "POST",
      body: "{}",
    });
    assert.equal(bad.status, 400);

    const exchange = await fetch(`${url}/api/ss/auth/exchange`, {
      method: "POST",
      body: "{}",
    });
    assert.equal(exchange.status, 401);
    assert.equal((await exchange.json()).error, "link_used_or_expired");
  });
});

test("a route the board does not show is a loud 404, and CORS lets the app's origin in", async () => {
  await withServer("admin/SignIn", async (url) => {
    const missing = await fetch(`${url}/api/ss/admins`);
    assert.equal(missing.status, 404);
    assert.equal((await missing.json()).error, "not_in_fixture");
    assert.equal((await fetch(`${url}/elsewhere`)).status, 404);

    const preflight = await fetch(`${url}/api/ss/auth/link`, {
      method: "OPTIONS",
    });
    assert.equal(preflight.status, 204);
    assert.equal(preflight.headers.get("access-control-allow-origin"), "*");
    assert.match(
      preflight.headers.get("access-control-allow-headers"),
      /authorization/,
    );
  });
});

test("a body past 16 KiB is refused without being parsed", async () => {
  await withServer("admin/SignIn", async (url) => {
    const response = await fetch(`${url}/api/ss/auth/link`, {
      method: "POST",
      body: JSON.stringify({ email: "a".repeat(40_000) }),
    });
    assert.equal(response.status, 400);
  });
});
