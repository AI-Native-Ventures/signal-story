// Offline tests for the PayFast sandbox spike. Nothing here contacts PayFast:
// every network call is a stub, and the only socket is a loopback listener.
// Run: ./bin/node --test scripts/ss/payfast-sandbox-spike.test.mjs

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { after, describe, test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  API_HOST,
  CELL_PLACEHOLDER,
  DEFAULT_FIXTURES_DIR,
  EMAIL_PLACEHOLDER,
  Refusal,
  SANDBOX_HOST,
  TOKEN_PLACEHOLDER,
  apiRequest,
  apiSignature,
  assertClean,
  assertSandboxHost,
  assertSandboxUrl,
  buildCheckout,
  REFUND_KEEP_KEYS,
  createCheckoutServer,
  createItnServer,
  describePlan,
  formEncode,
  loadCredentials,
  main,
  parameterString,
  parseNotifyBase,
  recordItn,
  safeJson,
  scrub,
  signCheckout,
  signItn,
} from "./payfast-sandbox-spike.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const scriptPath = path.join(here, "payfast-sandbox-spike.mjs");
const vector = JSON.parse(
  fs.readFileSync(
    path.join(DEFAULT_FIXTURES_DIR, "signature_vector.json"),
    "utf8",
  ),
);

const FAKE_ENV = {
  SS_PAYFAST_SANDBOX_MERCHANT_ID: "mid-SECRET-12345",
  SS_PAYFAST_SANDBOX_KEY: "key-SECRET-67890",
  SS_PAYFAST_SANDBOX_PASSPHRASE: "pass-SECRET-abcde",
};
const FAKE_CREDS = {
  merchantId: FAKE_ENV.SS_PAYFAST_SANDBOX_MERCHANT_ID,
  merchantKey: FAKE_ENV.SS_PAYFAST_SANDBOX_KEY,
  passphrase: FAKE_ENV.SS_PAYFAST_SANDBOX_PASSPHRASE,
};
const SECRET_VALUES = Object.values(FAKE_ENV);
const REAL_TOKEN = "3f1c2a9e-5b7d-4e8f-9a1b-2c3d4e5f6a7b";
const CARD = "4000000000000002";
const EM_DASH = String.fromCharCode(0x2014);
const REFUND_ID = "dc0521d3-55fe-469b-8a00-b647310d760f";

const tmpDirs = [];
function tmp() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ss-payfast-spike-"));
  tmpDirs.push(dir);
  return dir;
}
after(() => {
  for (const dir of tmpDirs) {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

/** Run the real script file in a child process with a minimal, explicit env. */
function runScript(args, extraEnv) {
  const env = { PATH: process.env.PATH ?? "" };
  for (const key of ["SystemRoot", "TEMP", "TMP", "HOME", "USERPROFILE"]) {
    if (process.env[key] !== undefined) {
      env[key] = process.env[key];
    }
  }
  return spawnSync(process.execPath, [scriptPath, ...args], {
    env: { ...env, ...extraEnv },
    encoding: "utf8",
    timeout: 20000,
  });
}

/** Run main() in this process with captured output and a stub fetch. */
async function runMain(args, env, extra = {}) {
  const lines = [];
  const errs = [];
  const code = await main(args, env, {
    out: (l) => lines.push(l),
    err: (l) => errs.push(l),
    now: () => new Date("2026-12-10T08:00:00Z"),
    fetch: async () => {
      throw new Error("network is not available in tests");
    },
    keepRunning: false,
    ...extra,
  });
  return { code, stdout: lines.join("\n"), stderr: errs.join("\n") };
}

function assertNoSecrets(text) {
  for (const secret of [...SECRET_VALUES, REAL_TOKEN, CARD]) {
    assert.ok(!text.includes(secret), "output must not contain a secret value");
  }
}

function itnBody(pairs, creds = FAKE_CREDS, { badSignature = false } = {}) {
  const signature = badSignature
    ? "0".repeat(32)
    : signItn(pairs, creds.passphrase);
  const params = new URLSearchParams();
  for (const [n, v] of pairs) {
    params.append(n, v);
  }
  params.append("signature", signature);
  return params.toString();
}

function itnPairs(overrides = {}) {
  const base = {
    m_payment_id: "ss-spike-0001",
    pf_payment_id: "1234567",
    payment_status: "COMPLETE",
    item_name: "Signal Story sandbox spike",
    amount_gross: "300.00",
    amount_fee: "-6.90",
    amount_net: "293.10",
    custom_str1: `card ${CARD}`,
    name_first: "Real",
    name_last: "Person",
    email_address: "someone@example.org",
    merchant_id: FAKE_CREDS.merchantId,
    token: REAL_TOKEN,
    billing_date: "2026-12-25",
    ...overrides,
  };
  return Object.entries(base);
}

// ---------------------------------------------------------------------------
// 1. Signer against the vector copied from crates/buzz-relay/src/payfast.rs
// ---------------------------------------------------------------------------

describe("signer", () => {
  test("ITN signature matches the vector (incoming rule, empties kept)", () => {
    assert.equal(
      parameterString(vector.itn.pairs, vector.itn.passphrase, {
        skipEmpty: false,
      }),
      vector.itn.parameter_string,
    );
    assert.equal(
      signItn(vector.itn.pairs, vector.itn.passphrase),
      vector.itn.md5,
    );
  });

  test("the vector's empty fields really matter: skipping them gives another hash", () => {
    assert.notEqual(
      signCheckout(vector.itn.pairs, vector.itn.passphrase),
      vector.itn.md5,
    );
  });

  test("checkout signature matches the vector (outgoing rule, empties skipped)", () => {
    assert.equal(
      parameterString(vector.checkout.pairs, vector.checkout.passphrase, {
        skipEmpty: true,
      }),
      vector.checkout.parameter_string,
    );
    assert.equal(
      signCheckout(vector.checkout.pairs, vector.checkout.passphrase),
      vector.checkout.md5,
    );
  });

  test("API signature matches the vector (sorted, passphrase included)", () => {
    assert.equal(
      apiSignature(vector.api.fields, vector.api.passphrase),
      vector.api.md5,
    );
  });

  test("encoding: reserved bytes, spaces and a trimmed passphrase", () => {
    const text = parameterString(
      vector.encoding.pairs,
      vector.encoding.passphrase,
      { skipEmpty: false },
    );
    assert.equal(text, vector.encoding.parameter_string);
    assert.equal(
      signCheckout(vector.encoding.pairs, vector.encoding.passphrase),
      vector.encoding.md5,
    );
    assert.equal(
      parameterString([["a", "b"]], "  padded  ", { skipEmpty: false }),
      "a=b&passphrase=padded",
    );
  });
});

// ---------------------------------------------------------------------------
// 2. Refusals
// ---------------------------------------------------------------------------

describe("refusals", () => {
  test("exits 2 with 'refusing: not the sandbox' when SS_PAYFAST_HOST is www.payfast.co.za", () => {
    const r = runScript(["plan"], {
      ...FAKE_ENV,
      SS_PAYFAST_HOST: "www.payfast.co.za",
    });
    assert.equal(r.status, 2);
    assert.match(r.stderr, /^refusing: not the sandbox/);
    assert.equal(r.stdout, "");
  });

  test("every host except the exact sandbox host is refused", () => {
    for (const host of [
      "www.payfast.co.za",
      "api.payfast.co.za",
      "payfast.co.za",
      "SANDBOX.payfast.co.za",
      "sandbox.payfast.co.za:443",
      "sandbox.payfast.co.za.evil.example",
      "evilsandbox.payfast.co.za",
      "sandbox.payfast.co.za ",
      "",
    ]) {
      assert.throws(
        () => assertSandboxHost({ SS_PAYFAST_HOST: host }),
        Refusal,
        `host ${JSON.stringify(host)}`,
      );
    }
    assert.equal(assertSandboxHost({}), SANDBOX_HOST);
    assert.equal(
      assertSandboxHost({ SS_PAYFAST_HOST: SANDBOX_HOST }),
      SANDBOX_HOST,
    );
  });

  test("the host refusal comes before the credential check", () => {
    const r = runScript(["plan"], { SS_PAYFAST_HOST: "www.payfast.co.za" });
    assert.equal(r.status, 2);
    assert.match(r.stderr, /not the sandbox/);
  });

  test("missing credentials exit 2 and name the variable, never a value", () => {
    for (const name of Object.keys(FAKE_ENV)) {
      const env = { ...FAKE_ENV };
      delete env[name];
      const r = runScript(["plan"], env);
      assert.equal(r.status, 2, name);
      assert.ok(r.stderr.includes(`refusing: missing ${name}`), r.stderr);
      assertNoSecrets(r.stderr + r.stdout);
    }
    assert.throws(
      () => loadCredentials({ ...FAKE_ENV, SS_PAYFAST_SANDBOX_KEY: "" }),
      Refusal,
    );
  });

  test("API URLs are allowed only with testing=true; other hosts never", () => {
    assert.doesNotThrow(() =>
      assertSandboxUrl(`https://${API_HOST}/refunds/1?testing=true`),
    );
    assert.doesNotThrow(() =>
      assertSandboxUrl(`https://${SANDBOX_HOST}/eng/process`),
    );
    assert.throws(
      () => assertSandboxUrl(`https://${API_HOST}/refunds/1`),
      Refusal,
    );
    assert.throws(
      () => assertSandboxUrl(`https://${API_HOST}/refunds/1?testing=false`),
      Refusal,
    );
    assert.throws(
      () => assertSandboxUrl("https://www.payfast.co.za/eng/process"),
      Refusal,
    );
    assert.throws(
      () => assertSandboxUrl(`http://${SANDBOX_HOST}/eng/process`),
      Refusal,
    );
    assert.throws(
      () => assertSandboxUrl(`https://user:pw@${SANDBOX_HOST}/eng/process`),
      Refusal,
    );
    assert.throws(
      () => assertSandboxUrl(`https://${SANDBOX_HOST}:8443/eng/process`),
      Refusal,
    );
    assert.throws(() => assertSandboxUrl("not a url"), Refusal);
  });

  test("the notify URL must be public https", () => {
    assert.equal(
      parseNotifyBase({
        SS_PAYFAST_NOTIFY_URL: "https://tunnel.example.test/x?y=1",
      }),
      "https://tunnel.example.test",
    );
    assert.throws(
      () =>
        parseNotifyBase({
          SS_PAYFAST_NOTIFY_URL: "http://tunnel.example.test",
        }),
      Refusal,
    );
    assert.throws(
      () =>
        parseNotifyBase({ SS_PAYFAST_NOTIFY_URL: "https://localhost:3000" }),
      Refusal,
    );
    assert.throws(() => parseNotifyBase({}), Refusal);
  });

  test("serve exits 2 on an http notify URL and starts no server", async () => {
    const r = await runMain(["serve"], {
      ...FAKE_ENV,
      SS_PAYFAST_NOTIFY_URL: "http://tunnel.example.test",
    });
    if (r.code && typeof r.code.close === "function") {
      r.code.close(); // a server was started: the refusal is missing
    }
    assert.equal(r.code, 2);
    assert.match(r.stderr, /must be https/);
    assert.equal(r.stdout, "");
  });

  test("a live host is refused through main() before any network call", async () => {
    let called = false;
    const r = await runMain(
      ["adhoc", "--amount-cents", "1000"],
      { ...FAKE_ENV, SS_PAYFAST_HOST: "www.payfast.co.za" },
      {
        fetch: async () => {
          called = true;
          throw new Error("must not be reached");
        },
      },
    );
    assert.equal(r.code, 2);
    assert.equal(called, false);
  });
});

// ---------------------------------------------------------------------------
// 3. Checkout builder
// ---------------------------------------------------------------------------

describe("checkout builder", () => {
  const base = {
    notifyBase: "https://tunnel.example.test",
    credentials: FAKE_CREDS,
    mPaymentId: "ss-spike-0001",
  };
  const asObject = (c) => Object.fromEntries(c.fields);

  test("first scenario carries the exact values from the brief, in PayFast's order", () => {
    const c = buildCheckout({ ...base, scenario: "first" });
    const f = asObject(c);
    assert.equal(f.amount, "300.00");
    assert.equal(f.recurring_amount, "500.00");
    assert.equal(f.billing_date, "2026-12-25");
    assert.equal(f.frequency, "3");
    assert.equal(f.cycles, "0");
    assert.equal(f.subscription_type, "1");
    assert.equal(f.notify_url, "https://tunnel.example.test/itn");
    assert.equal(c.action, `https://${SANDBOX_HOST}/eng/process`);
    assert.deepEqual(
      c.fields.map(([n]) => n),
      [
        "merchant_id",
        "merchant_key",
        "notify_url",
        "email_address",
        "m_payment_id",
        "amount",
        "item_name",
        "subscription_type",
        "billing_date",
        "recurring_amount",
        "frequency",
        "cycles",
        "signature",
      ],
    );
  });

  test("the signature covers every field before it", () => {
    const c = buildCheckout({ ...base });
    const unsigned = c.fields.filter(([n]) => n !== "signature");
    assert.equal(
      asObject(c).signature,
      signCheckout(unsigned, FAKE_CREDS.passphrase),
    );
  });

  test("the checkout signer reproduces the vector's string for the vector's fields", () => {
    const c = buildCheckout({
      scenario: "first",
      buyer: "none",
      notifyBase: "https://example.test",
      mPaymentId: "ss-spike-0001",
      credentials: {
        merchantId: "test-merchant-id",
        merchantKey: "test-merchant-key",
        passphrase: "test-passphrase",
      },
    });
    assert.equal(asObject(c).signature, vector.checkout.md5);
  });

  test("tokenise scenario has subscription_type 2 and no recurring fields", () => {
    const f = asObject(buildCheckout({ ...base, scenario: "tokenise" }));
    assert.equal(f.subscription_type, "2");
    for (const name of [
      "recurring_amount",
      "billing_date",
      "frequency",
      "cycles",
    ]) {
      assert.ok(!(name in f), name);
    }
  });

  test("buyer variants: email, cell number only, neither", () => {
    assert.equal(
      asObject(buildCheckout({ ...base, buyer: "email" })).email_address,
      EMAIL_PLACEHOLDER,
    );
    const cell = asObject(buildCheckout({ ...base, buyer: "cell" }));
    assert.equal(cell.cell_number, CELL_PLACEHOLDER);
    assert.ok(!("email_address" in cell));
    const none = asObject(buildCheckout({ ...base, buyer: "none" }));
    assert.ok(!("email_address" in none) && !("cell_number" in none));
  });

  test("a per-payment notify tag and a payment method pass through; junk is refused", () => {
    const f = asObject(
      buildCheckout({ ...base, notifyTag: "pay-a", paymentMethod: "cc" }),
    );
    assert.equal(f.notify_url, "https://tunnel.example.test/itn?tag=pay-a");
    assert.equal(f.payment_method, "cc");
    assert.throws(
      () => buildCheckout({ ...base, notifyTag: "a&b=c" }),
      Refusal,
    );
    assert.throws(
      () => buildCheckout({ ...base, paymentMethod: "CC; drop" }),
      Refusal,
    );
    assert.throws(() => buildCheckout({ ...base, scenario: "nope" }), Refusal);
    assert.throws(
      () => buildCheckout({ ...base, billingDate: "tomorrow" }),
      Refusal,
    );
  });

  test("plan output hides the merchant id, key, passphrase and signature", async () => {
    const r = await runMain(["plan"], {
      ...FAKE_ENV,
      SS_PAYFAST_NOTIFY_URL: "https://tunnel.example.test",
    });
    assert.equal(r.code, 0);
    assert.match(r.stdout, /amount = 300\.00/);
    assert.match(r.stdout, /recurring_amount = 500\.00/);
    assert.match(r.stdout, /merchant_key = \[hidden\]/);
    assertNoSecrets(r.stdout + r.stderr);
    const c = buildCheckout({ ...base });
    const signature = asObject(c).signature;
    assert.ok(!r.stdout.includes(signature));
    assert.ok(!describePlan(c).join("\n").includes(signature));
  });

  test("plan works through the real process too, and prints no secret", () => {
    const r = runScript(["plan", "--buyer", "cell"], {
      ...FAKE_ENV,
      SS_PAYFAST_NOTIFY_URL: "https://tunnel.example.test",
    });
    assert.equal(r.status, 0, r.stderr);
    assertNoSecrets(r.stdout + r.stderr);
    assert.match(r.stdout, /cell_number/);
  });
});

// ---------------------------------------------------------------------------
// 4. Scrubber and the fixture rules
// ---------------------------------------------------------------------------

describe("scrubber", () => {
  test("tokens are replaced with the placeholder, by key and by shape", () => {
    const out = scrub(
      {
        token: REAL_TOKEN,
        note: `see ${REAL_TOKEN} and dc0521d3-55fe-269b-fa00-b647310d760f`,
      },
      FAKE_CREDS,
    );
    assert.equal(out.token, TOKEN_PLACEHOLDER);
    assert.equal(out.note, `see ${TOKEN_PLACEHOLDER} and ${TOKEN_PLACEHOLDER}`);
  });

  test("a token key is replaced even when the value is not shaped like a uuid", () => {
    assert.equal(
      scrub({ token: "not-a-uuid-123" }, FAKE_CREDS).token,
      TOKEN_PLACEHOLDER,
    );
  });

  test("card-like digit runs go, plain ids and amounts stay", () => {
    const out = scrub(
      {
        a: `pan ${CARD}`,
        b: "4000 0000 0000 0002",
        c: "4000-0000-0000-0002",
        d: "1234567",
        e: "300.00",
        f: 4000000000000002,
      },
      FAKE_CREDS,
    );
    assert.ok(!/\d{13,}/.test(JSON.stringify(out)));
    assert.equal(out.d, "1234567");
    assert.equal(out.e, "300.00");
  });

  test("credentials are removed in raw and encoded forms", () => {
    const odd = "a b&c-long";
    const creds = { ...FAKE_CREDS, passphrase: odd };
    const out = scrub(
      {
        url: `https://x.example.test/?k=${encodeURIComponent(odd)}&p=${formEncode(odd)}&m=${FAKE_CREDS.merchantId}`,
        body: `merchant_key=${FAKE_CREDS.merchantKey}&raw=${odd}`,
      },
      creds,
    );
    const text = JSON.stringify(out);
    assertNoSecrets(text);
    for (const variant of [odd, encodeURIComponent(odd), formEncode(odd)]) {
      assert.ok(!text.includes(variant), "passphrase variant left behind");
    }
  });

  test("buyer details become the sample buyer", () => {
    const out = scrub(
      {
        email_address: "someone@example.org",
        name_first: "Real",
        name_last: "Person",
        cell_number: "0821234567",
        other: "mail me at x@y.org",
      },
      FAKE_CREDS,
    );
    assert.equal(out.email_address, EMAIL_PLACEHOLDER);
    assert.equal(out.name_first, "Ada");
    assert.equal(out.cell_number, CELL_PLACEHOLDER);
    assert.equal(out.other, `mail me at ${EMAIL_PLACEHOLDER}`);
  });

  test("assertClean rejects each leak and passes the placeholder", () => {
    assert.throws(
      () => assertClean(`x ${CARD} y`, FAKE_CREDS),
      /13 or more digits/,
    );
    assert.throws(
      () => assertClean("x 4000 0000 0000 0002 y", FAKE_CREDS),
      /digits/,
    );
    assert.throws(
      () => assertClean(`token ${REAL_TOKEN}`, FAKE_CREDS),
      /token-shaped/,
    );
    assert.throws(
      () => assertClean(`m ${FAKE_CREDS.merchantId}`, FAKE_CREDS),
      /credential/,
    );
    assert.throws(
      () =>
        assertClean(
          `k ${encodeURIComponent(FAKE_CREDS.passphrase)}`,
          FAKE_CREDS,
        ),
      /credential/,
    );
    assert.doesNotThrow(() =>
      assertClean(`token ${TOKEN_PLACEHOLDER}`, FAKE_CREDS),
    );
  });

  test("safeJson never returns a leaking document", () => {
    const text = safeJson(
      { token: REAL_TOKEN, card: CARD, merchant_id: FAKE_CREDS.merchantId },
      FAKE_CREDS,
    );
    assertNoSecrets(text);
    assert.ok(text.includes(TOKEN_PLACEHOLDER));
  });
});

describe("recorded fixtures in the repository", () => {
  const dir = DEFAULT_FIXTURES_DIR;
  // Repeats are saved as name.2.json, name.3.json and so on.
  const allowed = (name) =>
    name === "signature_vector.json" ||
    /^(itn_first_payment|itn_recurring|itn_failed|refund_response)(\.\d+)?\.json$/.test(
      name,
    );
  const realValues = [
    "10000100", // the public sandbox merchant id, still never recorded
    ...Object.entries(process.env)
      .filter(([k, v]) => k.startsWith("SS_PAYFAST_SANDBOX_") && v)
      .map(([, v]) => v),
  ].filter((v) => v.length >= 4);

  test("the fixtures folder holds only the five known files", () => {
    for (const name of fs.readdirSync(dir)) {
      assert.ok(allowed(name), `unexpected fixture ${name}`);
    }
    assert.ok(fs.existsSync(path.join(dir, "signature_vector.json")));
  });

  test("no fixture has a 13 to 19 digit run, a merchant id or a real token", () => {
    for (const name of fs.readdirSync(dir)) {
      const text = fs.readFileSync(path.join(dir, name), "utf8");
      assert.ok(!/\d{13,19}/.test(text), `${name}: digit run`);
      for (const value of realValues) {
        assert.ok(
          !text.includes(value),
          `${name}: merchant or credential value`,
        );
      }
      const uuidRe =
        /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;
      const allowedIds = new Set();
      if (name.startsWith("refund_response")) {
        // Only refund ids under id, payment_id or refund_id may stay readable.
        const walk = (node, key) => {
          if (Array.isArray(node)) {
            for (const item of node) walk(item, key);
          } else if (node && typeof node === "object") {
            for (const [k, v] of Object.entries(node)) walk(v, k);
          } else if (
            typeof node === "string" &&
            REFUND_KEEP_KEYS.has(key) &&
            /^[0-9a-f-]{36}$/i.test(node)
          ) {
            allowedIds.add(node);
          }
        };
        walk(JSON.parse(text), "");
      }
      for (const uuid of text.match(uuidRe) ?? []) {
        assert.ok(
          uuid === TOKEN_PLACEHOLDER || allowedIds.has(uuid),
          `${name}: token not replaced`,
        );
      }
    }
  });

  test("the findings document has the same clean bill", () => {
    const doc = path.join(
      here,
      "..",
      "..",
      "docs",
      "ss",
      "payfast-first-payment.md",
    );
    const text = fs.readFileSync(doc, "utf8");
    assert.ok(!/\d{13,19}/.test(text), "digit run in findings");
    for (const value of realValues) {
      assert.ok(!text.includes(value), "credential value in findings");
    }
    assert.ok(!text.includes(EM_DASH), "em-dash in findings");
  });
});

// ---------------------------------------------------------------------------
// 5. ITN recorder
// ---------------------------------------------------------------------------

describe("ITN recorder", () => {
  test("records a scrubbed first-payment fixture and says token=present, never the token", async () => {
    const outDir = tmp();
    const result = await recordItn({
      rawBody: itnBody(itnPairs()),
      requestUrl: "/itn?tag=pay-a",
      credentials: FAKE_CREDS,
      expect: "first",
      outDir,
      postback: async () => "VALID",
      now: () => new Date("2026-12-10T08:00:00Z"),
    });
    assert.equal(result.name, "itn_first_payment");
    const text = fs.readFileSync(
      path.join(outDir, "itn_first_payment.json"),
      "utf8",
    );
    const doc = JSON.parse(text);
    assertNoSecrets(text + result.summary);
    assert.equal(doc.fields.token, TOKEN_PLACEHOLDER);
    assert.equal(doc.fields.merchant_id, "[merchant-id]");
    assert.equal(doc.fields.email_address, EMAIL_PLACEHOLDER);
    assert.equal(doc.fields.amount_gross, "300.00");
    assert.equal(doc.fields.pf_payment_id, "1234567");
    assert.equal(doc.signature_check.valid, true);
    assert.equal(doc.postback, "VALID");
    assert.equal(doc.request.path, "/itn?tag=pay-a");
    assert.match(result.summary, /token=present/);
    assert.match(result.summary, /signature=valid/);
    assert.ok(!("signature" in doc.fields));
  });

  test("a wrong signature is still recorded, flagged invalid", async () => {
    const outDir = tmp();
    const result = await recordItn({
      rawBody: itnBody(itnPairs(), FAKE_CREDS, { badSignature: true }),
      requestUrl: "/itn",
      credentials: FAKE_CREDS,
      outDir,
    });
    const doc = JSON.parse(fs.readFileSync(result.file, "utf8"));
    assert.equal(doc.signature_check.valid, false);
    assert.equal(doc.postback, "skipped");
    assert.match(result.summary, /signature=INVALID/);
  });

  test("names the file by outcome: failed, recurring, first", async () => {
    const outDir = tmp();
    const failed = await recordItn({
      rawBody: itnBody(itnPairs({ payment_status: "FAILED" })),
      requestUrl: "/itn",
      credentials: FAKE_CREDS,
      outDir,
    });
    assert.equal(failed.name, "itn_failed");
    const recurring = await recordItn({
      rawBody: itnBody(itnPairs()),
      requestUrl: "/itn",
      credentials: FAKE_CREDS,
      outDir,
      expect: "recurring",
    });
    assert.equal(recurring.name, "itn_recurring");
    assert.deepEqual(fs.readdirSync(outDir).sort(), [
      "itn_failed.json",
      "itn_recurring.json",
    ]);
  });

  test("a second ITN of the same kind gets its own file and the first is kept", async () => {
    const outDir = tmp();
    const args = {
      rawBody: itnBody(itnPairs()),
      requestUrl: "/itn?tag=a",
      credentials: FAKE_CREDS,
      outDir,
    };
    const first = await recordItn(args);
    const second = await recordItn({
      ...args,
      requestUrl: "/itn?tag=merchant",
    });
    const third = await recordItn(args);
    assert.deepEqual(fs.readdirSync(outDir).sort(), [
      "itn_first_payment.2.json",
      "itn_first_payment.3.json",
      "itn_first_payment.json",
    ]);
    assert.equal(path.basename(first.file), "itn_first_payment.json");
    assert.equal(path.basename(second.file), "itn_first_payment.2.json");
    assert.equal(path.basename(third.file), "itn_first_payment.3.json");
    assert.equal(
      JSON.parse(fs.readFileSync(first.file, "utf8")).request.path,
      "/itn?tag=a",
    );
    assert.equal(
      JSON.parse(fs.readFileSync(second.file, "utf8")).request.path,
      "/itn?tag=merchant",
    );
  });

  test("the scrubbed summary is shown before the write, so a failed write loses nothing", async () => {
    const dir = tmp();
    const notADirectory = path.join(dir, "file-in-the-way");
    fs.writeFileSync(notADirectory, "x");
    const seen = [];
    await assert.rejects(
      recordItn({
        rawBody: itnBody(itnPairs()),
        requestUrl: "/itn",
        credentials: FAKE_CREDS,
        outDir: notADirectory,
        onSummary: (line) => seen.push(line),
      }),
    );
    assert.equal(seen.length, 1);
    assert.match(seen[0], /amount_gross=300\.00/);
    assertNoSecrets(seen[0]);
  });

  test("a postback that throws is recorded as an error, not a crash", async () => {
    const outDir = tmp();
    const r = await recordItn({
      rawBody: itnBody(itnPairs()),
      requestUrl: "/itn",
      credentials: FAKE_CREDS,
      outDir,
      postback: async () => {
        throw new Error("boom");
      },
    });
    assert.equal(JSON.parse(fs.readFileSync(r.file, "utf8")).postback, "error");
  });
});

describe("local server", () => {
  function request(port, { method, pathname, headers, body }) {
    return new Promise((resolve, reject) => {
      const req = http.request(
        { host: "127.0.0.1", port, method, path: pathname, headers },
        (res) => {
          const chunks = [];
          res.on("data", (c) => chunks.push(c));
          res.on("end", () =>
            resolve({
              status: res.statusCode,
              text: Buffer.concat(chunks).toString("utf8"),
            }),
          );
        },
      );
      req.on("error", reject);
      req.end(body);
    });
  }

  async function start(extra = {}) {
    const outDir = tmp();
    const logs = [];
    const checkout = buildCheckout({
      notifyBase: "https://tunnel.example.test",
      credentials: FAKE_CREDS,
    });
    const server = createItnServer({
      credentials: FAKE_CREDS,
      outDir,
      postback: async () => "VALID",
      log: (l) => logs.push(l),
      now: () => new Date("2026-12-10T08:00:00Z"),
      ...extra,
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    return { server, outDir, logs, port: server.address().port, checkout };
  }

  test("an ITN posted through the tunnel is answered 200 and recorded clean", async () => {
    const { server, outDir, logs, port } = await start();
    try {
      const res = await request(port, {
        method: "POST",
        pathname: "/itn?tag=pay-a",
        headers: {
          host: "abc.tunnel.example.test",
          "content-type": "application/x-www-form-urlencoded",
        },
        body: itnBody(itnPairs()),
      });
      assert.equal(res.status, 200);
      await server.idle();
      const text = fs.readFileSync(
        path.join(outDir, "itn_first_payment.json"),
        "utf8",
      );
      assertNoSecrets(text + logs.join("\n"));
      assert.match(logs.join("\n"), /signature=valid postback=VALID/);
    } finally {
      server.close();
    }
  });

  test("two ITNs for one payment (per-payment URL and merchant URL) are both kept", async () => {
    const { server, outDir, logs, port } = await start();
    try {
      for (const tag of ["a", "merchant"]) {
        const res = await request(port, {
          method: "POST",
          pathname: `/itn?tag=${tag}`,
          headers: { host: "abc.tunnel.example.test" },
          body: itnBody(itnPairs()),
        });
        assert.equal(res.status, 200);
        await server.idle();
      }
      assert.deepEqual(fs.readdirSync(outDir).sort(), [
        "itn_first_payment.2.json",
        "itn_first_payment.json",
      ]);
      const paths = fs
        .readdirSync(outDir)
        .map((n) => JSON.parse(fs.readFileSync(path.join(outDir, n), "utf8")))
        .map((d) => d.request.path)
        .sort();
      assert.deepEqual(paths, ["/itn?tag=a", "/itn?tag=merchant"]);
      assert.equal(logs.filter((l) => l.startsWith("ITN received")).length, 2);
      assert.ok(!logs.some((l) => l.startsWith("ITN not saved")));
    } finally {
      server.close();
    }
  });

  test("a failed write still shows the ITN summary in the log", async () => {
    const dir = tmp();
    const blocked = path.join(dir, "blocked");
    fs.writeFileSync(blocked, "x");
    const { server, logs, port } = await start({ outDir: blocked });
    try {
      await request(port, {
        method: "POST",
        pathname: "/itn",
        headers: { host: "x.example.test" },
        body: itnBody(itnPairs()),
      });
      await server.idle();
      assert.ok(logs.some((l) => l.startsWith("ITN received")));
      assert.ok(logs.some((l) => l.startsWith("ITN not saved")));
    } finally {
      server.close();
    }
  });

  test("the ITN listener has no route to the checkout form, whatever Host or path", async () => {
    const { server, port, checkout } = await start();
    try {
      for (const pathname of [
        "/checkout",
        "/checkout/",
        "/checkout/anything",
        "/",
      ]) {
        for (const host of [
          `127.0.0.1:${port}`,
          `localhost:${port}`,
          "abc.tunnel.example.test",
        ]) {
          const res = await request(port, {
            method: "GET",
            pathname,
            headers: { host },
          });
          assert.equal(res.status, 404, `${host} ${pathname}`);
          assert.ok(!res.text.includes(FAKE_CREDS.merchantKey));
          assert.ok(!res.text.includes("merchant_key"));
        }
      }
      assert.ok(checkout.fields.some(([n]) => n === "merchant_key"));
    } finally {
      server.close();
    }
  });

  test("the checkout page is served only on its own listener, behind the secret path", async () => {
    const { server: itn, outDir, port: itnPort, checkout } = await start();
    const secretPath = "0123456789abcdef0123456789abcdef";
    const page = createCheckoutServer({ checkout, secretPath });
    await new Promise((resolve) => page.listen(0, "127.0.0.1", resolve));
    const pagePort = page.address().port;
    try {
      assert.notEqual(pagePort, itnPort);
      const ok = await request(pagePort, {
        method: "GET",
        pathname: `/checkout/${secretPath}`,
        headers: { host: `127.0.0.1:${pagePort}` },
      });
      assert.equal(ok.status, 200);
      assert.match(
        ok.text,
        /action="https:\/\/sandbox\.payfast\.co\.za\/eng\/process"/,
      );
      assert.match(ok.text, /name="recurring_amount" value="500\.00"/);
      // A tunnel that rewrites Host to localhost still gets nothing without the path.
      for (const pathname of [
        "/checkout",
        "/checkout/",
        "/checkout/wrong",
        "/",
      ]) {
        const bad = await request(pagePort, {
          method: "GET",
          pathname,
          headers: { host: `localhost:${pagePort}` },
        });
        assert.equal(bad.status, 404, pathname);
        assert.ok(!bad.text.includes(FAKE_CREDS.merchantKey));
      }
      assert.deepEqual(
        fs.readdirSync(outDir),
        [],
        "the signed form is never written to disk",
      );
    } finally {
      page.close();
      itn.close();
    }
  });

  test("an oversized ITN is refused with 413 and nothing is written", async () => {
    const { server, outDir, port } = await start();
    try {
      const res = await request(port, {
        method: "POST",
        pathname: "/itn",
        headers: { host: "x.example.test" },
        body: "a=".concat("b".repeat(70 * 1024)),
      });
      assert.equal(res.status, 413);
      assert.deepEqual(fs.readdirSync(outDir), []);
    } finally {
      server.close();
    }
  });

  test("serve through main() uses two ports and the tunnelled one never serves the form", async () => {
    const outDir = tmp();
    const r = await runMain(["serve", "--out", outDir], {
      ...FAKE_ENV,
      SS_PAYFAST_NOTIFY_URL: "https://tunnel.example.test",
    });
    const servers = r.code;
    assert.ok(
      servers && typeof servers.close === "function",
      "returns the running servers when keepRunning is false",
    );
    try {
      assertNoSecrets(r.stdout + r.stderr);
      assert.notEqual(servers.itnPort, servers.checkoutPort);
      assert.ok(
        r.stdout.includes(
          `http://127.0.0.1:${servers.checkoutPort}/checkout/${servers.secretPath}`,
        ),
      );
      assert.match(r.stdout, /tunnel only this port/);
      const viaTunnelPort = await request(servers.itnPort, {
        method: "GET",
        pathname: `/checkout/${servers.secretPath}`,
        headers: { host: `localhost:${servers.itnPort}` },
      });
      assert.equal(viaTunnelPort.status, 404);
      const viaPage = await request(servers.checkoutPort, {
        method: "GET",
        pathname: `/checkout/${servers.secretPath}`,
        headers: { host: `127.0.0.1:${servers.checkoutPort}` },
      });
      assert.equal(viaPage.status, 200);
      assert.ok(
        viaPage.text.includes(FAKE_CREDS.merchantKey),
        "the form carries the key",
      );
    } finally {
      servers.close();
    }
  });

  test("serve refuses the same port for the ITN listener and the checkout page", async () => {
    const r = await runMain(["serve"], {
      ...FAKE_ENV,
      SS_PAYFAST_NOTIFY_URL: "https://tunnel.example.test",
      SS_SPIKE_PORT: "8791",
      SS_SPIKE_CHECKOUT_PORT: "8791",
    });
    if (r.code && typeof r.code.close === "function") {
      r.code.close();
    }
    assert.equal(r.code, 2);
    assert.match(r.stderr, /must differ/);
  });
});

// ---------------------------------------------------------------------------
// 6. API calls
// ---------------------------------------------------------------------------

describe("API calls", () => {
  function fakeFetch(responseBody, status = 200) {
    const calls = [];
    const impl = async (url, init) => {
      calls.push({ url: String(url), init });
      return { status, text: async () => JSON.stringify(responseBody) };
    };
    return { impl, calls };
  }

  test("signs the headers and body exactly as the vector says and adds testing=true", async () => {
    const { impl, calls } = fakeFetch({ status: "success" });
    await apiRequest({
      method: "POST",
      apiPath: "/subscriptions/abc/adhoc",
      body: { amount: 1000, item_name: "Extra pack" },
      credentials: {
        merchantId: "test-merchant-id",
        merchantKey: "unused",
        passphrase: "test-passphrase",
      },
      fetchImpl: impl,
      now: () => new Date("2026-12-10T08:00:00Z"),
    });
    assert.equal(calls.length, 1);
    const { url, init } = calls[0];
    assert.equal(
      url,
      `https://${API_HOST}/subscriptions/abc/adhoc?testing=true`,
    );
    assert.equal(init.headers.signature, vector.api.md5);
    assert.equal(init.headers.timestamp, "2026-12-10T08:00:00+00:00");
    assert.equal(init.headers["merchant-id"], "test-merchant-id");
    assert.equal(init.headers.version, "v1");
    assert.deepEqual(JSON.parse(init.body), {
      amount: 1000,
      item_name: "Extra pack",
    });
    assert.equal(init.redirect, "error");
  });

  test("adhoc prints a scrubbed answer and never the token or the path", async () => {
    const { impl, calls } = fakeFetch({
      code: 200,
      status: "success",
      data: { response: true, message: `charged ${REAL_TOKEN} on ${CARD}` },
    });
    const r = await runMain(
      ["adhoc", "--amount-cents", "1000"],
      { ...FAKE_ENV, SS_PAYFAST_SANDBOX_TOKEN: REAL_TOKEN },
      { fetch: impl },
    );
    assert.equal(r.code, 0);
    assert.ok(
      calls[0].url.includes(`/subscriptions/${REAL_TOKEN}/adhoc?testing=true`),
    );
    assertNoSecrets(r.stdout + r.stderr);
    assert.match(r.stdout, /adhoc: http 200/);
  });

  test("adhoc and fetch refuse a missing or malformed token and bad amounts", async () => {
    assert.equal(
      (await runMain(["adhoc", "--amount-cents", "1000"], FAKE_ENV)).code,
      2,
    );
    assert.equal(
      (
        await runMain(["adhoc", "--amount-cents", "1000"], {
          ...FAKE_ENV,
          SS_PAYFAST_SANDBOX_TOKEN: "../../x",
        })
      ).code,
      2,
    );
    assert.equal(
      (
        await runMain(["adhoc", "--amount-cents", "10.50"], {
          ...FAKE_ENV,
          SS_PAYFAST_SANDBOX_TOKEN: REAL_TOKEN,
        })
      ).code,
      2,
    );
    assert.equal((await runMain(["fetch"], FAKE_ENV)).code, 2);
  });

  const refundResponse = {
    code: 200,
    status: "success",
    data: {
      response: {
        id: REFUND_ID,
        payment_id: "1234567",
        merchant_id: FAKE_CREDS.merchantId,
        refund_amount: 50.0,
        status: "COMPLETE",
        note: `for token ${REAL_TOKEN}`,
        token: REAL_TOKEN,
      },
    },
  };

  test("refund records a scrubbed refund_response.json and prints a readable refund id", async () => {
    const outDir = tmp();
    const { impl, calls } = fakeFetch(refundResponse);
    const r = await runMain(
      [
        "refund",
        "--payment-id",
        "1234567",
        "--amount-cents",
        "5000",
        "--out",
        outDir,
      ],
      FAKE_ENV,
      { fetch: impl },
    );
    assert.equal(r.code, 0, r.stderr);
    assert.ok(calls[0].url.includes("/refunds/1234567?testing=true"));
    assert.equal(JSON.parse(calls[0].init.body).amount, 5000);
    const text = fs.readFileSync(
      path.join(outDir, "refund_response.json"),
      "utf8",
    );
    assertNoSecrets(text + r.stdout);
    const doc = JSON.parse(text);
    assert.equal(doc.http_status, 200);
    assert.equal(doc.body.data.response.merchant_id, "[merchant-id]");
    // The refund id stays readable, payment tokens do not.
    assert.equal(doc.body.data.response.id, REFUND_ID);
    assert.equal(doc.body.data.response.token, TOKEN_PLACEHOLDER);
    assert.equal(doc.body.data.response.note, `for token ${TOKEN_PLACEHOLDER}`);
    assert.ok(
      r.stdout.includes(
        `refund id (for refund-status --refund-id): ${REFUND_ID}`,
      ),
    );
  });

  test("a second refund is printed and saved next to the first, never lost", async () => {
    const outDir = tmp();
    const { impl, calls } = fakeFetch(refundResponse);
    const args = ["refund", "--payment-id", "1234567", "--out", outDir];
    const first = await runMain([...args, "--amount-cents", "5000"], FAKE_ENV, {
      fetch: impl,
    });
    const secondId = "11111111-2222-4333-8444-555555555555";
    const secondFetch = fakeFetch({
      ...refundResponse,
      data: { response: { ...refundResponse.data.response, id: secondId } },
    });
    const second = await runMain(
      [...args, "--amount-cents", "30000"],
      FAKE_ENV,
      { fetch: secondFetch.impl },
    );
    assert.equal(first.code, 0);
    assert.equal(second.code, 0, second.stderr);
    assert.equal(calls.length, 1);
    assert.equal(secondFetch.calls.length, 1);
    assert.deepEqual(fs.readdirSync(outDir).sort(), [
      "refund_response.2.json",
      "refund_response.json",
    ]);
    assert.ok(second.stdout.includes(secondId));
    assert.ok(second.stdout.includes("saved as refund_response.2.json"));
    assert.equal(
      JSON.parse(
        fs.readFileSync(path.join(outDir, "refund_response.json"), "utf8"),
      ).body.data.response.id,
      REFUND_ID,
    );
  });

  test("the refund answer is printed even when the fixture cannot be written", async () => {
    const dir = tmp();
    const blocked = path.join(dir, "blocked");
    fs.writeFileSync(blocked, "x");
    const { impl } = fakeFetch(refundResponse);
    const r = await runMain(
      [
        "refund",
        "--payment-id",
        "1234567",
        "--amount-cents",
        "5000",
        "--out",
        blocked,
      ],
      FAKE_ENV,
      { fetch: impl },
    );
    assert.equal(r.code, 1);
    assert.ok(r.stdout.includes("refund: http 200"));
    assert.ok(r.stdout.includes(REFUND_ID));
    assertNoSecrets(r.stdout + r.stderr);
  });

  test("refund-status keeps the refund id readable but never a token", async () => {
    const { impl } = fakeFetch(refundResponse);
    const r = await runMain(
      ["refund-status", "--refund-id", REFUND_ID],
      FAKE_ENV,
      {
        fetch: impl,
      },
    );
    assert.equal(r.code, 0);
    assert.ok(r.stdout.includes(REFUND_ID));
    assertNoSecrets(r.stdout);
  });

  test("refund-status and an error response print scrubbed text", async () => {
    const { impl } = fakeFetch(
      {
        code: 400,
        status: "failure",
        data: { response: `bad request for ${FAKE_CREDS.merchantId}` },
      },
      400,
    );
    const r = await runMain(
      ["refund-status", "--refund-id", "abc-123"],
      FAKE_ENV,
      { fetch: impl },
    );
    assert.equal(r.code, 1);
    assertNoSecrets(r.stdout + r.stderr);
  });

  test("a thrown network error is reported without secrets", async () => {
    const r = await runMain(
      ["fetch"],
      { ...FAKE_ENV, SS_PAYFAST_SANDBOX_TOKEN: REAL_TOKEN },
      {
        fetch: async () => {
          throw new Error(
            `connect failed for ${FAKE_CREDS.passphrase} ${REAL_TOKEN}`,
          );
        },
      },
    );
    assert.equal(r.code, 1);
    assert.ok(!r.stderr.includes(FAKE_CREDS.passphrase));
  });
});

describe("help and usage", () => {
  test("help lists the commands and needs no credentials", async () => {
    const r = await runMain(["help"], {});
    assert.equal(r.code, 0);
    assert.match(r.stdout, /refund-status/);
  });

  test("no em-dash anywhere in the script or this test", () => {
    for (const file of [scriptPath, fileURLToPath(import.meta.url)]) {
      assert.ok(!fs.readFileSync(file, "utf8").includes(EM_DASH), file);
    }
  });
});
