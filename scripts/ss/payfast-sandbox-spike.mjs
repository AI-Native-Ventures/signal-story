// PayFast sandbox spike (Signal Story Phase 3, task P3-T03).
//
// Answers, with recorded evidence, the seven questions in
// docs/ss/payfast-first-payment.md. It talks to the PayFast SANDBOX only.
//
// Rules this file enforces (each has a test that fails when it is removed):
//   1. It refuses to run unless SS_PAYFAST_HOST is exactly sandbox.payfast.co.za
//      (or unset). Exit code 2, message starts with "refusing:".
//   2. It refuses to run without the three sandbox credentials, which only ever
//      come from environment variables typed by the person running it.
//   3. Every outgoing URL goes through assertSandboxUrl: https, the sandbox
//      host, or the API host with testing=true. Nothing else.
//   4. The ITN listener refuses a notify URL that is not https.
//   5. It never prints or writes a merchant id, key, passphrase, card number or
//      token. Everything that leaves this process goes through scrub() and
//      assertClean() first. The signed checkout form (which must carry the
//      merchant key to the PayFast page) is served from memory on 127.0.0.1 and
//      is never written to disk or printed.
//
// Commands (run with ./bin/node scripts/ss/payfast-sandbox-spike.mjs <command>):
//   plan           print the checkout fields with credentials hidden (no network)
//   serve          local page that posts the signed checkout to the sandbox, plus
//                  the ITN recorder on /itn
//   adhoc          charge an amount against a token (SS_PAYFAST_SANDBOX_TOKEN)
//   fetch          read a subscription token's state
//   refund         create a refund and record the response
//   refund-status  read a refund
//   help           this list

import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

export const SANDBOX_HOST = "sandbox.payfast.co.za";
export const API_HOST = "api.payfast.co.za";
export const TOKEN_PLACEHOLDER = "00000000-0000-4000-8000-000000000000";
export const EMAIL_PLACEHOLDER = "ada@example.test";
export const CELL_PLACEHOLDER = "0710000000";
const DIGITS_REMOVED = "[digits-removed]";
const MAX_ITN_BYTES = 64 * 1024;

const here = path.dirname(fileURLToPath(import.meta.url));
export const DEFAULT_FIXTURES_DIR = path.resolve(
  here,
  "..",
  "..",
  "crates",
  "buzz-relay",
  "src",
  "ss",
  "p3",
  "pay",
  "fixtures",
);

/** A refusal is not a crash: exit code 2, message starts with "refusing:". */
export class Refusal extends Error {}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

/** The host must be exactly the sandbox host. No normalising, no suffix match. */
export function assertSandboxHost(env) {
  const host =
    env.SS_PAYFAST_HOST === undefined ? SANDBOX_HOST : env.SS_PAYFAST_HOST;
  if (host !== SANDBOX_HOST) {
    throw new Refusal(
      `not the sandbox (SS_PAYFAST_HOST must be exactly ${SANDBOX_HOST})`,
    );
  }
  return host;
}

const CREDENTIAL_VARS = [
  ["merchantId", "SS_PAYFAST_SANDBOX_MERCHANT_ID"],
  ["merchantKey", "SS_PAYFAST_SANDBOX_KEY"],
  ["passphrase", "SS_PAYFAST_SANDBOX_PASSPHRASE"],
];

/** Credentials come from the environment only. Names are reported, values never. */
export function loadCredentials(env) {
  const out = {};
  for (const [field, name] of CREDENTIAL_VARS) {
    const value = env[name];
    if (value === undefined || value === "") {
      throw new Refusal(`missing ${name}`);
    }
    out[field] = value;
  }
  return out;
}

/** Every URL this script contacts or serves a form for passes through here. */
export function assertSandboxUrl(urlString) {
  let url;
  try {
    url = new URL(urlString);
  } catch {
    throw new Refusal("not the sandbox (unparseable URL)");
  }
  if (url.protocol !== "https:" || url.username || url.password || url.port) {
    throw new Refusal("not the sandbox (https on the default port only)");
  }
  if (url.hostname === SANDBOX_HOST) {
    return url;
  }
  if (url.hostname === API_HOST && url.searchParams.get("testing") === "true") {
    return url;
  }
  throw new Refusal("not the sandbox (host or testing=true flag wrong)");
}

/** The notify URL is where PayFast posts ITNs, so it must be a public https URL. */
export function parseNotifyBase(env) {
  const raw = env.SS_PAYFAST_NOTIFY_URL;
  if (raw === undefined || raw === "") {
    throw new Refusal(
      "missing SS_PAYFAST_NOTIFY_URL (a public https tunnel to the ITN listener)",
    );
  }
  let url;
  try {
    url = new URL(raw);
  } catch {
    throw new Refusal("SS_PAYFAST_NOTIFY_URL is not a URL");
  }
  if (url.protocol !== "https:") {
    throw new Refusal("SS_PAYFAST_NOTIFY_URL must be https");
  }
  if (["localhost", "127.0.0.1", "::1", "[::1]"].includes(url.hostname)) {
    throw new Refusal(
      "SS_PAYFAST_NOTIFY_URL must be reachable from the internet",
    );
  }
  return url.origin;
}

// ---------------------------------------------------------------------------
// Signer (matches crates/buzz-relay/src/payfast.rs)
// ---------------------------------------------------------------------------

/** application/x-www-form-urlencoded as PayFast's samples build it. */
export function formEncode(value) {
  let out = "";
  for (const byte of Buffer.from(String(value), "utf8")) {
    const ch = String.fromCharCode(byte);
    if (/[A-Za-z0-9*\-._]/.test(ch)) {
      out += ch;
    } else if (byte === 0x20) {
      out += "+";
    } else {
      out += `%${byte.toString(16).toUpperCase().padStart(2, "0")}`;
    }
  }
  return out;
}

export function md5Hex(text) {
  return crypto.createHash("md5").update(text, "utf8").digest("hex");
}

/** name=value pairs joined by &, values encoded, passphrase (trimmed) last. */
export function parameterString(pairs, passphrase, { skipEmpty }) {
  const parts = [];
  for (const [name, value] of pairs) {
    if (skipEmpty && value === "") {
      continue;
    }
    parts.push(`${name}=${formEncode(value)}`);
  }
  if (passphrase !== "") {
    parts.push(`passphrase=${formEncode(passphrase.trim())}`);
  }
  return parts.join("&");
}

/** Outgoing checkout form: empty values are skipped. */
export function signCheckout(pairs, passphrase) {
  return md5Hex(parameterString(pairs, passphrase, { skipEmpty: true }));
}

/** Incoming ITN: every received field except signature, empties kept. */
export function signItn(pairs, passphrase) {
  return md5Hex(parameterString(pairs, passphrase, { skipEmpty: false }));
}

/** API calls: headers plus body fields plus passphrase, sorted by name. */
export function apiParameterString(fields, passphrase) {
  const pairs = Object.entries(fields).map(([name, value]) => [
    name,
    formEncode(String(value).trim()),
  ]);
  pairs.push(["passphrase", formEncode(passphrase.trim())]);
  pairs.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
  return pairs.map(([name, value]) => `${name}=${value}`).join("&");
}

export function apiSignature(fields, passphrase) {
  return md5Hex(apiParameterString(fields, passphrase));
}

function signaturesMatch(computedHex, submitted) {
  if (typeof submitted !== "string" || !/^[0-9a-f]{32}$/i.test(submitted)) {
    return false;
  }
  return crypto.timingSafeEqual(
    Buffer.from(computedHex, "hex"),
    Buffer.from(submitted.toLowerCase(), "hex"),
  );
}

// ---------------------------------------------------------------------------
// Checkout builder
// ---------------------------------------------------------------------------

/**
 * Scenarios:
 *   first    one subscription whose first amount differs (Option A):
 *            amount 300.00 now, recurring_amount 500.00 on billing_date.
 *   tokenise tokenisation only (subscription_type 2), for Option B.
 * Buyer: email (default), cell (cell_number instead of email), none.
 * Field order follows PayFast's documented order.
 */
export function buildCheckout({
  scenario = "first",
  buyer = "email",
  paymentMethod,
  notifyBase,
  notifyTag,
  billingDate = "2026-12-25",
  mPaymentId = `ss-spike-${crypto.randomBytes(4).toString("hex")}`,
  credentials,
}) {
  if (!["first", "tokenise"].includes(scenario)) {
    throw new Refusal("scenario must be first or tokenise");
  }
  if (!["email", "cell", "none"].includes(buyer)) {
    throw new Refusal("buyer must be email, cell or none");
  }
  if (paymentMethod !== undefined && !/^[a-z]{2,3}$/.test(paymentMethod)) {
    throw new Refusal("payment-method must be a short lowercase code");
  }
  if (!/^\d{4}-\d{2}-\d{2}$/.test(billingDate)) {
    throw new Refusal("billing-date must be YYYY-MM-DD");
  }
  if (notifyTag !== undefined && !/^[A-Za-z0-9_-]{1,32}$/.test(notifyTag)) {
    throw new Refusal(
      "notify-tag must be 1 to 32 letters, digits, dash or underscore",
    );
  }
  const notifyUrl = `${notifyBase}/itn${notifyTag ? `?tag=${notifyTag}` : ""}`;
  const pairs = [
    ["merchant_id", credentials.merchantId],
    ["merchant_key", credentials.merchantKey],
    ["notify_url", notifyUrl],
  ];
  if (buyer === "email") {
    pairs.push(["email_address", EMAIL_PLACEHOLDER]);
  } else if (buyer === "cell") {
    pairs.push(["cell_number", CELL_PLACEHOLDER]);
  }
  pairs.push(
    ["m_payment_id", mPaymentId],
    ["amount", "300.00"],
    ["item_name", "Signal Story sandbox spike"],
  );
  if (paymentMethod) {
    pairs.push(["payment_method", paymentMethod]);
  }
  if (scenario === "first") {
    pairs.push(
      ["subscription_type", "1"],
      ["billing_date", billingDate],
      ["recurring_amount", "500.00"],
      ["frequency", "3"],
      ["cycles", "0"],
    );
  } else {
    pairs.push(["subscription_type", "2"]);
  }
  const signature = signCheckout(pairs, credentials.passphrase);
  return {
    action: `https://${SANDBOX_HOST}/eng/process`,
    fields: [...pairs, ["signature", signature]],
    mPaymentId,
    scenario,
    buyer,
  };
}

const HIDDEN_FIELDS = new Set(["merchant_id", "merchant_key", "signature"]);

/** Human-readable plan with every credential-derived value hidden. */
export function describePlan(checkout) {
  const lines = [`post to: ${checkout.action}`];
  for (const [name, value] of checkout.fields) {
    lines.push(`  ${name} = ${HIDDEN_FIELDS.has(name) ? "[hidden]" : value}`);
  }
  return lines;
}

function escapeHtml(text) {
  return String(text)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

/** The page the person opens. Held in memory only, served to 127.0.0.1 only. */
export function checkoutPage(checkout) {
  assertSandboxUrl(checkout.action);
  const inputs = checkout.fields
    .map(
      ([n, v]) =>
        `<input type="hidden" name="${escapeHtml(n)}" value="${escapeHtml(v)}">`,
    )
    .join("\n    ");
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PayFast sandbox spike</title></head>
<body>
  <p>Scenario: ${escapeHtml(checkout.scenario)}. Reference: ${escapeHtml(checkout.mPaymentId)}.</p>
  <form method="post" action="${escapeHtml(checkout.action)}">
    ${inputs}
    <button type="submit">Continue to the PayFast sandbox</button>
  </form>
</body></html>
`;
}

// ---------------------------------------------------------------------------
// Scrubber
// ---------------------------------------------------------------------------

const UUID_RE =
  /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;
const EMAIL_RE = /[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g;
// 13 to 19 digits, optionally spaced or dashed like a printed card number.
const DIGIT_RUN_RE = /\d(?:[ -]?\d){12,18}/g;

const KEY_RULES = {
  token: TOKEN_PLACEHOLDER,
  signature: "[scrubbed]",
  merchant_id: "[merchant-id]",
  "merchant-id": "[merchant-id]",
  merchant_key: "[merchant-key]",
  passphrase: "[passphrase]",
  email_address: EMAIL_PLACEHOLDER,
  confirmation_address: EMAIL_PLACEHOLDER,
  name_first: "Ada",
  name_last: "Test",
  cell_number: CELL_PLACEHOLDER,
};

function secretVariants(value) {
  return [...new Set([value, formEncode(value), encodeURIComponent(value)])];
}

function scrubDigits(text) {
  return text
    .split(TOKEN_PLACEHOLDER)
    .map((part) => part.replace(DIGIT_RUN_RE, DIGITS_REMOVED))
    .join(TOKEN_PLACEHOLDER);
}

function scrubString(text, secrets, key) {
  if (text === "") {
    return text;
  }
  if (Object.hasOwn(KEY_RULES, key)) {
    return KEY_RULES[key];
  }
  let out = text;
  const labels = [
    [secrets.merchantId, "[merchant-id]"],
    [secrets.merchantKey, "[merchant-key]"],
    [secrets.passphrase, "[passphrase]"],
  ];
  for (const [secret, label] of labels) {
    if (!secret) {
      continue;
    }
    for (const variant of secretVariants(secret)) {
      if (secret.length >= 4) {
        out = out.split(variant).join(label);
      } else if (out === variant) {
        out = label;
      }
    }
  }
  out = out.replace(UUID_RE, TOKEN_PLACEHOLDER);
  out = out.replace(EMAIL_RE, EMAIL_PLACEHOLDER);
  return scrubDigits(out);
}

/** Deep copy with every secret, token, card-like number and buyer detail replaced. */
export function scrub(node, secrets, key = "") {
  if (Array.isArray(node)) {
    return node.map((item) => scrub(item, secrets, key));
  }
  if (node !== null && typeof node === "object") {
    return Object.fromEntries(
      Object.entries(node).map(([k, v]) => [k, scrub(v, secrets, k)]),
    );
  }
  if (typeof node === "number") {
    return /\d{13,}/.test(String(node)) ? DIGITS_REMOVED : node;
  }
  if (typeof node === "string") {
    return scrubString(node, secrets, key.toLowerCase());
  }
  return node;
}

/**
 * Last line of defence before anything is written or printed. Throws without
 * echoing the offending value.
 */
export function assertClean(text, secrets) {
  // Covers plain runs and spaced or dashed card-style runs (13 to 19 digits).
  const withoutPlaceholder = text.split(TOKEN_PLACEHOLDER).join("");
  if (new RegExp(DIGIT_RUN_RE.source).test(withoutPlaceholder)) {
    throw new Error("not clean: a run of 13 or more digits");
  }
  for (const uuid of text.match(UUID_RE) ?? []) {
    if (uuid !== TOKEN_PLACEHOLDER) {
      throw new Error("not clean: a token-shaped value");
    }
  }
  for (const secret of [
    secrets.merchantId,
    secrets.merchantKey,
    secrets.passphrase,
  ]) {
    if (!secret || secret.length < 4) {
      continue;
    }
    for (const variant of secretVariants(secret)) {
      if (text.includes(variant)) {
        throw new Error("not clean: a credential value");
      }
    }
  }
}

/** Serialise, check, and return text that is safe to print or write. */
export function safeJson(value, secrets) {
  const text = `${JSON.stringify(scrub(value, secrets), null, 2)}\n`;
  assertClean(text, secrets);
  return text;
}

// ---------------------------------------------------------------------------
// ITN recorder
// ---------------------------------------------------------------------------

function classify(fields, expect) {
  const status = String(fields.payment_status ?? "").toUpperCase();
  if (status === "FAILED" || status === "CANCELLED") {
    return "itn_failed";
  }
  return expect === "recurring" ? "itn_recurring" : "itn_first_payment";
}

/**
 * Verify, scrub and write one ITN. Returns a printable summary that holds only
 * non-secret facts. `postback` posts the fields back to PayFast for validation;
 * tests pass a stub, the real run passes postbackToSandbox.
 */
export async function recordItn({
  rawBody,
  requestUrl,
  credentials,
  expect,
  outDir,
  postback,
  now = () => new Date(),
  overwrite = false,
}) {
  const segments = rawBody.split("&").filter((s) => s !== "");
  const pairs = [...new URLSearchParams(rawBody)];
  const submitted = pairs.find(([name]) => name === "signature")?.[1];
  const signed = pairs.filter(([name]) => name !== "signature");
  const computed = signItn(signed, credentials.passphrase);
  const signatureValid = signaturesMatch(computed, submitted);
  const postbackBody = segments
    .filter((s) => !s.startsWith("signature="))
    .join("&");
  let postbackResult = "skipped";
  if (postback) {
    try {
      postbackResult = await postback(postbackBody);
    } catch {
      postbackResult = "error";
    }
  }
  const fields = {};
  for (const [name, value] of signed) {
    fields[name] = value;
  }
  const name = classify(fields, expect);
  const fixture = {
    recorded_at: now().toISOString(),
    source: "PayFast sandbox ITN, scrubbed by payfast-sandbox-spike.mjs",
    request: { path: requestUrl },
    signature_check: {
      valid: signatureValid,
      rule: "received fields in order, empties kept, passphrase appended",
    },
    postback: postbackResult,
    fields,
  };
  const text = safeJson(fixture, credentials);
  fs.mkdirSync(outDir, { recursive: true });
  const file = path.join(outDir, `${name}.json`);
  fs.writeFileSync(file, text, { flag: overwrite ? "w" : "wx" });
  const f = scrub(fields, credentials);
  return {
    name,
    file,
    summary:
      `ITN recorded as ${name}.json: payment_status=${f.payment_status ?? "-"} ` +
      `amount_gross=${f.amount_gross ?? "-"} m_payment_id=${f.m_payment_id ?? "-"} ` +
      `pf_payment_id=${f.pf_payment_id ?? "-"} token=${fields.token ? "present" : "absent"} ` +
      `signature=${signatureValid ? "valid" : "INVALID"} postback=${postbackResult}`,
  };
}

/** Real postback: PayFast's validate endpoint must answer exactly VALID. */
export function postbackToSandbox(fetchImpl) {
  return async (body) => {
    const url = assertSandboxUrl(`https://${SANDBOX_HOST}/eng/query/validate`);
    const res = await fetchImpl(url, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body,
      redirect: "error",
      signal: AbortSignal.timeout(20000),
    });
    const text = (await res.text()).trim();
    return text === "VALID" ? "VALID" : `not-valid(http ${res.status})`;
  };
}

/**
 * The local server. /itn takes PayFast's notification (reachable through the
 * person's tunnel). /checkout serves the signed form and answers only when the
 * Host header is loopback, so the tunnel can never expose the merchant key.
 */
export function createSpikeServer({
  credentials,
  checkout,
  outDir,
  expect,
  postback,
  log,
  now,
  overwrite,
}) {
  const pending = new Set();
  const server = http.createServer((req, res) => {
    const url = new URL(req.url ?? "/", "http://placeholder.invalid");
    const hostHeader = (req.headers.host ?? "").toLowerCase();
    const port = server.address()?.port;
    const loopback =
      hostHeader === `127.0.0.1:${port}` || hostHeader === `localhost:${port}`;
    if (
      req.method === "GET" &&
      url.pathname === "/checkout" &&
      checkout &&
      loopback
    ) {
      res.writeHead(200, {
        "content-type": "text/html; charset=utf-8",
        "cache-control": "no-store",
      });
      res.end(checkoutPage(checkout));
      return;
    }
    if (req.method === "POST" && url.pathname === "/itn") {
      const chunks = [];
      let size = 0;
      let tooBig = false;
      req.on("data", (chunk) => {
        size += chunk.length;
        if (size > MAX_ITN_BYTES) {
          tooBig = true;
          return;
        }
        chunks.push(chunk);
      });
      req.on("end", () => {
        if (tooBig) {
          res.writeHead(413).end();
          return;
        }
        res.writeHead(200).end();
        const job = recordItn({
          rawBody: Buffer.concat(chunks).toString("utf8"),
          requestUrl: `${url.pathname}${url.search}`,
          credentials,
          expect,
          outDir,
          postback,
          now,
          overwrite,
        })
          .then((r) => log(r.summary))
          .catch((e) =>
            log(`ITN not recorded: ${scrub(String(e.message), credentials)}`),
          )
          .finally(() => pending.delete(job));
        pending.add(job);
      });
      return;
    }
    res.writeHead(404).end();
  });
  server.idle = async () => {
    while (pending.size > 0) {
      await Promise.all([...pending]);
    }
  };
  return server;
}

// ---------------------------------------------------------------------------
// API calls (ad-hoc charge, subscription read, refunds)
// ---------------------------------------------------------------------------

export async function apiRequest({
  method,
  apiPath,
  body,
  credentials,
  fetchImpl,
  now,
}) {
  const url = assertSandboxUrl(`https://${API_HOST}${apiPath}?testing=true`);
  const timestamp = `${now().toISOString().slice(0, 19)}+00:00`;
  const signedFields = {
    "merchant-id": credentials.merchantId,
    timestamp,
    version: "v1",
  };
  for (const [k, v] of Object.entries(body ?? {})) {
    signedFields[k] = String(v);
  }
  const headers = {
    "merchant-id": credentials.merchantId,
    version: "v1",
    timestamp,
    signature: apiSignature(signedFields, credentials.passphrase),
  };
  if (body) {
    headers["content-type"] = "application/json";
  }
  const started = Date.now();
  const res = await fetchImpl(url, {
    method,
    headers,
    body: body ? JSON.stringify(body) : undefined,
    redirect: "error",
    signal: AbortSignal.timeout(20000),
  });
  const text = await res.text();
  let json = null;
  try {
    json = JSON.parse(text);
  } catch {
    json = { unparsed_body: text.slice(0, 500) };
  }
  return { status: res.status, elapsedMs: Date.now() - started, json };
}

const UUID_ONLY =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

function requireToken(env) {
  const token = env.SS_PAYFAST_SANDBOX_TOKEN;
  if (token === undefined || token === "") {
    throw new Refusal(
      "missing SS_PAYFAST_SANDBOX_TOKEN (copy it from the sandbox dashboard)",
    );
  }
  if (!UUID_ONLY.test(token)) {
    throw new Refusal("SS_PAYFAST_SANDBOX_TOKEN is not a token");
  }
  return token;
}

function requireCents(value, label) {
  if (!/^[1-9]\d{0,8}$/.test(value ?? "")) {
    throw new Refusal(`${label} must be whole cents, for example 1000`);
  }
  return Number(value);
}

function requirePaymentId(value) {
  if (!/^[0-9a-f-]{1,64}$/i.test(value ?? "")) {
    throw new Refusal(
      "payment-id must be the PayFast payment id (digits, or a uuid)",
    );
  }
  return value;
}

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

const HELP = `PayFast sandbox spike (sandbox only, refuses anything else)

Environment (typed by the person running it, never committed or printed):
  SS_PAYFAST_SANDBOX_MERCHANT_ID, SS_PAYFAST_SANDBOX_KEY, SS_PAYFAST_SANDBOX_PASSPHRASE
  SS_PAYFAST_NOTIFY_URL     public https URL that tunnels to the ITN listener (serve)
  SS_PAYFAST_SANDBOX_TOKEN  subscription token from the sandbox dashboard (adhoc, fetch)
  SS_PAYFAST_HOST           optional, must be sandbox.payfast.co.za
  SS_SPIKE_PORT             optional local port for serve (default: a free port)

Commands:
  plan           [--scenario first|tokenise] [--buyer email|cell|none] [--payment-method cc]
                 [--notify-tag a] [--billing-date 2026-12-25]
  serve          same options, plus [--expect first|recurring] [--out DIR] [--overwrite]
  adhoc          --amount-cents 1000 [--item-name "Extra pack"]
  fetch
  refund         --payment-id ID --amount-cents N [--reason text] [--out DIR] [--overwrite]
  refund-status  --refund-id ID
`;

function checkoutOptions(values) {
  return {
    scenario: values.scenario,
    buyer: values.buyer,
    paymentMethod: values["payment-method"],
    notifyTag: values["notify-tag"],
    billingDate: values["billing-date"],
  };
}

export async function main(argv, env, io) {
  const out = io.out;
  const err = io.err;
  let credentials = { merchantId: "", merchantKey: "", passphrase: "" };
  try {
    const { values, positionals } = parseArgs({
      args: argv,
      allowPositionals: true,
      strict: true,
      options: {
        scenario: { type: "string" },
        buyer: { type: "string" },
        "payment-method": { type: "string" },
        "notify-tag": { type: "string" },
        "billing-date": { type: "string" },
        expect: { type: "string" },
        out: { type: "string" },
        overwrite: { type: "boolean" },
        "amount-cents": { type: "string" },
        "item-name": { type: "string" },
        "payment-id": { type: "string" },
        "refund-id": { type: "string" },
        reason: { type: "string" },
      },
    });
    const command = positionals[0];
    if (command === undefined || command === "help") {
      out(HELP);
      return command === undefined ? 64 : 0;
    }
    // Refusals run before anything else, in this order.
    assertSandboxHost(env);
    credentials = loadCredentials(env);
    const outDir = values.out ? path.resolve(values.out) : DEFAULT_FIXTURES_DIR;
    const now = io.now ?? (() => new Date());
    const fetchImpl = io.fetch ?? globalThis.fetch;

    if (command === "plan") {
      const checkout = buildCheckout({
        ...checkoutOptions(values),
        notifyBase: env.SS_PAYFAST_NOTIFY_URL
          ? parseNotifyBase(env)
          : "https://notify.example.test",
        credentials,
      });
      for (const line of describePlan(checkout)) {
        out(line);
      }
      out("signature: computed, not shown");
      return 0;
    }

    if (command === "serve") {
      const notifyBase = parseNotifyBase(env);
      if (
        values.expect !== undefined &&
        !["first", "recurring"].includes(values.expect)
      ) {
        throw new Refusal("expect must be first or recurring");
      }
      const checkout = buildCheckout({
        ...checkoutOptions(values),
        notifyBase,
        credentials,
      });
      const server = createSpikeServer({
        credentials,
        checkout,
        outDir,
        expect: values.expect,
        postback: postbackToSandbox(fetchImpl),
        log: out,
        now,
        overwrite: values.overwrite === true,
      });
      const port = env.SS_SPIKE_PORT ? Number(env.SS_SPIKE_PORT) : 0;
      await new Promise((resolve) => server.listen(port, "127.0.0.1", resolve));
      const bound = server.address().port;
      out(
        `checkout page (this computer only): http://127.0.0.1:${bound}/checkout`,
      );
      out(`ITN listener: point ${notifyBase} at http://127.0.0.1:${bound}`);
      out(
        `reference: ${checkout.mPaymentId} (scenario ${checkout.scenario}, buyer ${checkout.buyer})`,
      );
      out("press Ctrl+C to stop");
      if (io.keepRunning === false) {
        return server;
      }
      await new Promise((resolve) => {
        server.on("close", resolve);
        process.once("SIGINT", () => server.close());
      });
      return 0;
    }

    if (command === "adhoc") {
      const token = requireToken(env);
      const amount = requireCents(values["amount-cents"], "amount-cents");
      const body = {
        amount,
        item_name: values["item-name"] ?? "Signal Story spike add-on",
      };
      const r = await apiRequest({
        method: "POST",
        apiPath: `/subscriptions/${token}/adhoc`,
        body,
        credentials,
        fetchImpl,
        now,
      });
      out(`adhoc: http ${r.status} in ${r.elapsedMs} ms`);
      out(safeJson(r.json, credentials));
      return r.status >= 200 && r.status < 300 ? 0 : 1;
    }

    if (command === "fetch") {
      const token = requireToken(env);
      const r = await apiRequest({
        method: "GET",
        apiPath: `/subscriptions/${token}/fetch`,
        credentials,
        fetchImpl,
        now,
      });
      out(`fetch: http ${r.status} in ${r.elapsedMs} ms`);
      out(safeJson(r.json, credentials));
      return r.status >= 200 && r.status < 300 ? 0 : 1;
    }

    if (command === "refund") {
      const id = requirePaymentId(values["payment-id"]);
      const amount = requireCents(values["amount-cents"], "amount-cents");
      const body = {
        amount,
        reason: values.reason ?? "Signal Story sandbox spike",
        notify_buyer: 0,
      };
      const r = await apiRequest({
        method: "POST",
        apiPath: `/refunds/${id}`,
        body,
        credentials,
        fetchImpl,
        now,
      });
      const fixture = {
        recorded_at: now().toISOString(),
        source:
          "PayFast sandbox refund call, scrubbed by payfast-sandbox-spike.mjs",
        request: {
          method: "POST",
          path: "/refunds/{payment id}",
          amount_cents: amount,
        },
        http_status: r.status,
        elapsed_ms: r.elapsedMs,
        body: r.json,
      };
      const text = safeJson(fixture, credentials);
      fs.mkdirSync(outDir, { recursive: true });
      const file = path.join(outDir, "refund_response.json");
      fs.writeFileSync(file, text, { flag: values.overwrite ? "w" : "wx" });
      out(
        `refund: http ${r.status} in ${r.elapsedMs} ms, recorded as refund_response.json`,
      );
      return r.status >= 200 && r.status < 300 ? 0 : 1;
    }

    if (command === "refund-status") {
      const id = requirePaymentId(values["refund-id"]);
      const r = await apiRequest({
        method: "GET",
        apiPath: `/refunds/${id}`,
        credentials,
        fetchImpl,
        now,
      });
      out(
        `refund-status: http ${r.status} in ${r.elapsedMs} ms at ${now().toISOString()}`,
      );
      out(safeJson(r.json, credentials));
      return r.status >= 200 && r.status < 300 ? 0 : 1;
    }

    throw new Refusal(`unknown command ${command}`);
  } catch (e) {
    if (e instanceof Refusal) {
      err(`refusing: ${e.message}`);
      return 2;
    }
    err(`error: ${scrub(String(e?.message ?? e), credentials)}`);
    return 1;
  }
}

function isEntryPoint() {
  if (!process.argv[1]) {
    return false;
  }
  return import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href;
}

if (isEntryPoint()) {
  const code = await main(process.argv.slice(2), process.env, {
    out: (line) => process.stdout.write(`${line}\n`),
    err: (line) => process.stderr.write(`${line}\n`),
  });
  process.exitCode = typeof code === "number" ? code : 0;
}
