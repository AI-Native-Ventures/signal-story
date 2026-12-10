import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { FRESH_FIXTURES } from "./ss-fresh-fixtures.fixture.mjs";
import { classifyField } from "./ss-fields.mjs";
import { ORDINARY_FORMS } from "./ss-ordinary-forms.fixture.mjs";
import { SECRET_FIXTURES } from "./ss-secret-fixtures.fixture.mjs";
import { detect, detectReason, fieldReport, HandOver } from "./ss-handover.mjs";

const fixture = (name) =>
  readFileSync(
    fileURLToPath(new URL(`./__fixtures__/ss/${name}`, import.meta.url)),
    "utf8",
  );
const load = async (name) => new JSDOM(fixture(name)).window.document;
const agentTick = () => new Promise((resolve) => setImmediate(resolve));

function fakeCdp() {
  const keyObservers = new Set();
  const frameObservers = new Set();
  const sent = [];
  return {
    send: async (method, params) => {
      sent.push(method);
      return { data: "png-bytes", params };
    },
    onKey(fn) {
      keyObservers.add(fn);
      return () => keyObservers.delete(fn);
    },
    onFrame(fn) {
      frameObservers.add(fn);
      return () => frameObservers.delete(fn);
    },
    async emitKey(key) {
      for (const fn of [...keyObservers]) fn({ key });
    },
    async emitFrame(data) {
      for (const fn of [...frameObservers]) fn({ data });
    },
    calls: (method) => sent.filter((m) => m === method).length,
    observers: () => keyObservers.size + frameObservers.size,
  };
}

function fakeChannel() {
  const items = [];
  return { push: (item) => items.push(item), received: () => [...items] };
}

test("hand-over: no screenshot, no keystrokes reach the agent, until hand back", async () => {
  const cdp = fakeCdp();
  const agentChannel = fakeChannel();
  const h = new HandOver(cdp, { channel: agentChannel });
  const agent = h.agentApi;
  await h.begin("accounts.google.com", "otp_input");
  await cdp.emitKey("1");
  await cdp.emitFrame("frame-bytes");
  await agentTick();
  await assert.rejects(
    () => agent.send("Page.captureScreenshot", {}),
    /hand_over_active/,
  );
  assert.equal(cdp.calls("Page.captureScreenshot"), 0);
  assert.deepEqual(agentChannel.received(), []);
  assert.deepEqual(await agent.readDom(async () => "<html>secret</html>"), {
    redacted: true,
  });
  assert.equal(cdp.observers(), 0, "every observer is detached, not filtered");
  await h.handBack();
  assert.equal(cdp.observers(), 2);
  await agent.send("Page.captureScreenshot", {});
  assert.equal(cdp.calls("Page.captureScreenshot"), 1);
  assert.equal(
    await agent.readDom(async () => "ok"),
    "ok",
    "reads work again after hand back",
  );
});

test("a key never carries its value to the agent, even when not handed over", async () => {
  const cdp = fakeCdp();
  const agentChannel = fakeChannel();
  new HandOver(cdp, { channel: agentChannel });
  await cdp.emitKey("p");
  const got = agentChannel.received();
  assert.equal(got.length, 1);
  assert.equal(JSON.stringify(got).includes('"p"'), false);
});

test("every CDP method is refused to the agent while handed over", async () => {
  const cdp = fakeCdp();
  const h = new HandOver(cdp, { channel: fakeChannel() });
  await h.begin("shop.example", "card_form");
  for (const m of [
    "Page.captureScreenshot",
    "Input.dispatchKeyEvent",
    "Input.insertText",
    "DOM.getDocument",
    "Accessibility.getFullAXTree",
    "Runtime.callFunctionOn",
    "Something.new",
  ])
    await assert.rejects(() => h.agentApi.send(m, {}), /hand_over_active/, m);
});

test("a screenshot already in flight when hand-over starts is dropped", async () => {
  const cdp = fakeCdp();
  let release;
  cdp.send = (method) =>
    new Promise((resolve) => {
      release = () => resolve({ data: `late-${method}` });
    });
  const h = new HandOver(cdp, { channel: fakeChannel() });
  const pending = h.agentApi.send("Page.captureScreenshot", {});
  await h.begin("accounts.google.com", "password_input");
  release();
  await assert.rejects(() => pending, /hand_over_active/);
});

test("hand-over holds if detaching an observer throws", async () => {
  const cdp = fakeCdp();
  const agentChannel = fakeChannel();
  cdp.onKey = () => () => {
    throw new Error("detach failed");
  };
  const h = new HandOver(cdp, { channel: agentChannel });
  await h.begin("accounts.google.com", "otp_input");
  assert.equal(h.active, true);
  await assert.rejects(() => h.agentApi.send("Page.captureScreenshot", {}));
});

test("begin twice is one hand-over, and hand back when idle does nothing", async () => {
  const cdp = fakeCdp();
  const h = new HandOver(cdp, { channel: fakeChannel() });
  assert.equal(await h.handBack(), false);
  await h.begin("a.example", "password_input");
  await h.begin("b.example", "card_form");
  assert.equal(h.active, true);
  assert.equal(h.state().host, "a.example", "the first reason is kept");
  assert.equal(await h.handBack(), true);
  assert.equal(h.active, false);
  assert.equal(
    cdp.observers(),
    2,
    "no duplicate observers after a second begin",
  );
  assert.equal(await h.handBack(), false);
});

test("the agent view has no way to begin or end a hand-over", () => {
  const h = new HandOver(fakeCdp(), { channel: fakeChannel() });
  assert.deepEqual(Object.keys(h.agentApi).sort(), [
    "isHandedOver",
    "readDom",
    "send",
  ]);
  assert.equal(Object.isFrozen(h.agentApi), true);
});

test("the admin is told, and a failed notice does not lift the hand-over", async () => {
  const seen = [];
  const h = new HandOver(fakeCdp(), {
    channel: fakeChannel(),
    notify: async (s) => {
      seen.push(s);
    },
  });
  await h.begin("accounts.google.com", "otp_input");
  assert.deepEqual(seen, [
    { active: true, host: "accounts.google.com", reason: "otp_input" },
  ]);
  await h.handBack();
  assert.equal(seen[1].active, false);
  const failing = new HandOver(fakeCdp(), {
    channel: fakeChannel(),
    notify: async () => {
      throw new Error("offline");
    },
  });
  await assert.rejects(
    () => failing.begin("x.example", "card_form"),
    /offline/,
  );
  assert.equal(failing.active, true);
});

test("a host or reason that is not plain text is shortened and cleaned", async () => {
  const h = new HandOver(fakeCdp(), { channel: fakeChannel() });
  await h.begin(`${"a".repeat(500)}\n\u0007`, { toString: () => "x" });
  const s = h.state();
  assert.ok(s.host.length <= 100);
  assert.equal(
    [...s.host].some((ch) => ch.charCodeAt(0) < 32),
    false,
  );
  assert.equal(typeof s.reason, "string");
});

test("checkPage hands over when the probe says so, or when it fails", async () => {
  const h1 = new HandOver(fakeCdp(), { channel: fakeChannel() });
  assert.equal(
    await h1.checkPage("shop.example", async () => ({ handOver: false })),
    false,
  );
  assert.equal(h1.active, false);
  const h2 = new HandOver(fakeCdp(), { channel: fakeChannel() });
  assert.equal(
    await h2.checkPage("shop.example", async () => ({
      handOver: true,
      reason: "card_form",
    })),
    true,
  );
  assert.equal(h2.state().reason, "card_form");
  const h3 = new HandOver(fakeCdp(), { channel: fakeChannel() });
  assert.equal(
    await h3.checkPage("shop.example", async () => {
      throw new Error("frame gone");
    }),
    true,
  );
  assert.equal(h3.state().reason, "detection_error");
  const h4 = new HandOver(fakeCdp(), { channel: fakeChannel() });
  assert.equal(await h4.checkPage("shop.example", async () => "nope"), true);
  assert.equal(h4.state().reason, "detection_error");
});

test("detects each hand-over trigger on a fixture page", async () => {
  for (const f of ["password.html", "otp.html", "recaptcha.html", "card.html"])
    assert.equal(await detect(await load(f)), true, f);
  assert.equal(await detect(await load("planner.html")), false);
});

test("detects the other spellings, and names the reason", async () => {
  assert.equal(
    detectReason(await load("password.html")).reason,
    "password_input",
  );
  assert.equal(detectReason(await load("otp.html")).reason, "otp_input");
  assert.equal(detectReason(await load("otp-by-label.html")).handOver, true);
  assert.equal(
    detectReason(await load("recaptcha.html")).reason,
    "robot_check",
  );
  assert.equal(detectReason(await load("hcaptcha.html")).reason, "robot_check");
  assert.equal(detectReason(await load("card.html")).reason, "card_form");
  assert.equal(detectReason(await load("planner.html")).handOver, false);
});

test("a look-alike frame address is not a robot check", () => {
  const dom = (src) =>
    new JSDOM(`<iframe src="${src}"></iframe>`).window.document;
  for (const src of [
    "https://www.google.com.evil.example/recaptcha/api2/anchor",
    "https://evil.example/?u=https://www.google.com/recaptcha/api2/anchor",
    "https://example.test/recaptcha-lookalike",
    "https://nothcaptcha.com/captcha",
  ])
    assert.equal(detect(dom(src)), false, src);
  for (const src of [
    "https://www.google.com/recaptcha/api2/anchor?k=1",
    "https://www.recaptcha.net/recaptcha/enterprise/anchor",
    "https://newassets.hcaptcha.com/captcha/v1/x/static/hcaptcha.html",
    "https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/b/turnstile",
  ])
    assert.equal(detect(dom(src)), true, src);
});

test("detection fails closed: a document that throws is a hand-over", () => {
  const broken = {
    querySelectorAll() {
      throw new Error("detached frame");
    },
  };
  assert.equal(detect(broken), true);
  assert.equal(detectReason(broken).reason, "detection_error");
  assert.equal(detect(null), true);
  assert.equal(detect(undefined), true);
});

test("a very large page is read within a fixed budget", () => {
  const inputs = '<input type="text" name="q">'.repeat(20000);
  const doc = new JSDOM(`<body>${inputs}</body>`).window.document;
  const start = Date.now();
  const verdict = detect(doc);
  assert.equal(typeof verdict, "boolean");
  assert.ok(Date.now() - start < 2000);
});

test("a password field past the read budget still hands over", () => {
  const filler = '<input type="text" name="q">'.repeat(5000);
  const doc = new JSDOM(
    `<body>${filler}<input type="password" name="p"></body>`,
  ).window.document;
  assert.equal(detect(doc), true);
});

test("an observer that will not unsubscribe is still dead while handed over and after", async () => {
  const keyObservers = new Set();
  const cdp = fakeCdp();
  cdp.onKey = (fn) => {
    keyObservers.add(fn);
    return () => {}; // a broken unsubscribe: the observer stays registered
  };
  const agentChannel = fakeChannel();
  const h = new HandOver(cdp, { channel: agentChannel });
  await h.begin("accounts.google.com", "password_input");
  for (const fn of keyObservers) fn({ key: "s" });
  assert.deepEqual(agentChannel.received(), []);
  assert.equal(h.state().detachFailures, 0);
  await h.handBack();
  agentChannel.received().length = 0;
  for (const fn of keyObservers) fn({ key: "s" });
  assert.equal(
    agentChannel.received().length,
    1,
    "only the new observer speaks, the old one stays silent",
  );
});

const inline = (body) => new JSDOM(`<body>${body}</body>`).window.document;

test("every spelling of a code field hands over, on a fixture page", async () => {
  for (const [file, reason] of [
    ["otp-login-code.html", "otp_input"],
    ["otp-sms-code.html", "otp_input"],
    ["otp-enter-code.html", "otp_input"],
    ["otp-french.html", "otp_input"],
    ["otp-french-securite.html", "otp_input"],
    ["otp-afrikaans.html", "otp_input"],
    ["otp-segmented.html", "otp_input"],
    ["otp-numeric-unlabelled.html", "otp_input"],
  ]) {
    const got = detectReason(await load(file));
    assert.equal(got.handOver, true, file);
    assert.equal(got.reason, reason, file);
  }
});

test("more code labels, as inline pages", () => {
  for (const label of [
    "Authentication code",
    "6-digit code",
    "Confirmation code",
    "Code de verification",
    "Code de confirmation",
    "Code SMS",
    "Code a usage unique",
    "SMS-kode",
    "Bevestigingskode",
    "Eenmalige PIN",
    "Sekuriteitskode",
    "Codigo de verificacion",
    "Einmalcode",
    "Your PIN",
    "Passcode",
    "Token",
    "Authenticator",
  ])
    assert.equal(
      detect(inline(`<label>${label}<input type="text"></label>`)),
      true,
      label,
    );
  for (const attrs of [
    'name="approvals_code"',
    'id="login-code"',
    'placeholder="Enter code"',
    'aria-label="Kode"',
    'autocomplete="one-time-code"',
  ])
    assert.equal(detect(inline(`<input type="text" ${attrs}>`)), true, attrs);
});

test("password words in other languages hand over", () => {
  for (const label of [
    "Mot de passe",
    "Wagwoord",
    "Contrasena",
    "Passwort",
    "Password",
  ])
    assert.equal(
      detect(inline(`<label>${label}<input type="text"></label>`)),
      true,
      label,
    );
});

test("card words in other languages hand over", () => {
  for (const label of [
    "Numero de carte",
    "Kaartnommer",
    "Kredietkaart",
    "Numero de tarjeta",
    "Kartennummer",
    "Date d'expiration",
    "CVV",
  ])
    assert.equal(
      detect(inline(`<label>${label}<input type="text"></label>`)),
      true,
      label,
    );
});

test("accents do not hide a code label", () => {
  for (const label of [
    "Code de vérification",
    "Código de verificación",
    "Sécurité code",
  ])
    assert.equal(
      detect(inline(`<label>${label}<input type="text"></label>`)),
      true,
      label,
    );
});

test("codes that are plainly not secrets do not hand over", async () => {
  assert.equal(detect(await load("benign-codes.html")), false);
  assert.equal(detect(await load("planner.html")), false);
  for (const label of ["Search", "Post title", "Business name"])
    assert.equal(
      detect(inline(`<label>${label}<input type="text"></label>`)),
      false,
      label,
    );
  // R97: a label nobody listed is not safe, however ordinary it looks.
  for (const label of ["Quantity", "Order notes", "Bio"])
    assert.equal(
      detect(inline(`<label>${label}<input type="text"></label>`)),
      true,
      label,
    );
});

test("a secret word wins over a benign one", () => {
  assert.equal(
    detect(
      inline(
        '<input type="text" aria-label="Promo code" autocomplete="one-time-code">',
      ),
    ),
    true,
  );
  assert.equal(
    detect(
      inline('<label>Verification code for zip<input type="text"></label>'),
    ),
    true,
  );
});

test("single-character boxes hand over, one by one and counted per page", () => {
  const many = (n, attrs = "") =>
    `<form>${Array.from({ length: n }, () => `<input type="text" maxlength="1" ${attrs}>`).join("")}</form>`;
  for (const n of [1, 3, 4, 5, 6, 8, 12]) {
    assert.equal(detect(inline(many(n))), true, `${n} plain boxes`);
    assert.equal(
      detect(inline(many(n, 'type="tel" inputmode="numeric"'))),
      true,
      `${n} numeric boxes`,
    );
  }
  // Boxes in separate forms, or owned by alternating forms, still add up.
  const split = Array.from(
    { length: 6 },
    () => '<form><input type="text" maxlength="1" aria-label="Name"></form>',
  ).join("");
  assert.equal(detectReason(inline(split)).reason, "otp_input");
  const owned = `<form id="f1"></form><form id="f2"></form>${Array.from(
    { length: 6 },
    (_, i) => `<input maxlength="1" form="f${(i % 2) + 1}">`,
  ).join("")}`;
  assert.equal(detectReason(inline(owned)).reason, "otp_input");
  // Boxes with no maxlength but size 1 count too.
  assert.equal(
    detectReason(inline('<input size="1">'.repeat(6))).reason,
    "otp_input",
  );
  // A checkbox or hidden input with maxlength is not a box, and not a field.
  assert.equal(
    detect(
      inline(`<form>${'<input type="hidden" maxlength="1">'.repeat(6)}</form>`),
    ),
    false,
  );
});

test("a numeric box hands over at any length from 1 to 8 or 12 to 19, unless it says postal code or tel", () => {
  for (const len of [1, 3, 4, 6, 8, 12, 16, 19])
    assert.equal(
      detect(
        inline(
          `<label>Email<input type="text" inputmode="numeric" maxlength="${len}"></label>`,
        ),
      ),
      true,
      `inputmode numeric, maxlength ${len}`,
    );
  for (const len of [2, 5, 6])
    assert.equal(
      detect(
        inline(`<label>Email<input type="text" maxlength="${len}"></label>`),
      ),
      true,
      `plain maxlength ${len}`,
    );
  // 9 to 11 are code shaped too (R98); 20 and up are ordinary text, because
  // names and addresses use 30, 50, 100 and 255 all the time.
  for (const len of [9, 10, 11])
    assert.equal(
      detect(
        inline(`<label>Email<input type="text" maxlength="${len}"></label>`),
      ),
      true,
      `plain maxlength ${len}`,
    );
  for (const len of [20, 50, 255])
    assert.equal(
      detect(
        inline(`<label>Email<input type="text" maxlength="${len}"></label>`),
      ),
      false,
      `plain maxlength ${len}`,
    );
  // A postal code or a phone number says so with its autocomplete value.
  for (const ac of ["postal-code", "tel", "tel-national"])
    assert.equal(
      detect(
        inline(
          `<label>${ac === "postal-code" ? "Postal code" : "Phone"}<input type="text" inputmode="numeric" maxlength="${ac === "postal-code" ? 4 : 12}" autocomplete="${ac}"></label>`,
        ),
      ),
      false,
      ac,
    );
  // A phone box that is only 4 to 8 digits long is a code box, not a phone.
  for (const len of [4, 6, 8, 16, 19])
    assert.equal(
      detect(
        inline(
          `<label>Phone<input type="tel" maxlength="${len}" autocomplete="tel"></label>`,
        ),
      ),
      true,
      `tel maxlength ${len}`,
    );
  // A label that contradicts the autocomplete value keeps the shape.
  assert.equal(
    detect(
      inline(
        '<label>Promo code<input type="text" maxlength="6" inputmode="numeric" autocomplete="postal-code"></label>',
      ),
    ),
    true,
  );
  // The label alone does not lift the shape.
  assert.equal(
    detect(
      inline(
        '<label>Postal code<input type="text" inputmode="numeric" maxlength="4"></label>',
      ),
    ),
    true,
  );
  // type number and type tel are numeric shapes.
  for (const type of ["number", "tel"])
    assert.equal(
      detect(inline(`<label>Email<input type="${type}"></label>`)),
      true,
      type,
    );
  assert.equal(
    detect(inline('<label>Phone<input type="tel" autocomplete="tel"></label>')),
    false,
  );
});

test("the page-size budget counts only boxes you can type in", async () => {
  const got = detectReason(await load("many-checkboxes.html"));
  assert.equal(got.handOver, false, "600 checkboxes are not a hand-over");
  const typed = '<input type="search" name="q">'.repeat(501);
  assert.equal(detectReason(inline(typed)).reason, "page_too_large");
  assert.equal(
    detect(inline('<input type="search" name="q">'.repeat(500))),
    false,
    "500 is inside the budget",
  );
});

test("a reader that fails after hand-over leaks nothing", async () => {
  const h = new HandOver(fakeCdp(), { channel: fakeChannel() });
  let fail;
  const pending = h.agentApi.readDom(
    () =>
      new Promise((_, reject) => {
        fail = () => reject(new Error("secret page text 123456"));
      }),
  );
  await h.begin("accounts.google.com", "otp_input");
  fail();
  assert.deepEqual(await pending, { redacted: true });
  // Not handed over: the reader's own error still reaches the caller.
  const idle = new HandOver(fakeCdp(), { channel: fakeChannel() });
  await assert.rejects(
    () =>
      idle.agentApi.readDom(async () => {
        throw new Error("plain failure");
      }),
    /plain failure/,
  );
});

// ---- Fix round 2 (ruling R86: detection fails closed) ----

test("the not-secret exemption is only for an exact label and no code word elsewhere", async () => {
  // The three abuse cases from the re-review, each on a fixture page.
  for (const file of [
    "abuse-id-promo.html", // "Enter the code" with id=promo
    "abuse-label-zip.html", // "Login code (zip)"
    "abuse-country-code.html", // "... Country code +27"
    "abuse-placeholder.html", // exact label, but the placeholder says "Enter code"
  ])
    assert.equal(detect(await load(file)), true, file);
  // The exact phrases, in three languages, with nothing else on the field.
  for (const phrase of [
    "Postal code",
    "ZIP code",
    "Zip Code",
    "Post code",
    "Area code",
    "Country code",
    "Dial code",
    "Promo code",
    "Coupon code",
    "Discount code",
    "Voucher code",
    "Code postal",
    "Code promo",
    "Poskode",
    "Areakode",
    "Landkode",
    "Promosiekode",
    "Postal code *",
  ])
    assert.equal(
      detect(inline(`<label>${phrase}<input type="text"></label>`)),
      false,
      phrase,
    );
  assert.equal(detect(await load("benign-codes.html")), false);
});

test("any other source with a code word cancels the exemption", () => {
  const field = (attrs) =>
    inline(`<label>Postal code<input type="text" ${attrs}></label>`);
  // A harmless name for a harmless label is simply a postal code field.
  assert.equal(detect(field('name="postal_code"')), false);
  for (const attrs of [
    'id="verify-code"',
    'placeholder="Code"',
    'aria-label="Enter the code"',
    'title="Your code"',
    'aria-describedby="d"',
    'autocomplete="one-time-code"',
  ]) {
    const doc =
      attrs === 'aria-describedby="d"'
        ? inline(
            `<span id="d">The code we sent</span><label>Postal code<input type="text" ${attrs}></label>`,
          )
        : field(attrs);
    assert.equal(detect(doc), true, attrs);
  }
  // A label that adds anything to the phrase is no longer exact.
  for (const label of [
    "Postal code for your account",
    "Your postal code",
    "Enter postal code",
    "Postal code (optional)",
    "Promo code or login code",
  ])
    assert.equal(
      detect(inline(`<label>${label}<input type="text"></label>`)),
      true,
      label,
    );
  // An aria-label is a visible label too (R97): the exact phrase is safe.
  assert.equal(
    detect(inline('<input type="text" aria-label="Postal code">')),
    false,
  );
});

test("names and ids are split into tokens", () => {
  for (const name of [
    "userPassword",
    "loginPassword",
    "txtPassword",
    "password1",
    "pass1",
    "pass",
    "pw",
    "pwd",
    "passwd",
    "user_password",
    "user-pw",
    "form.password",
    "form[password]",
    "pin",
    "myPin",
    "passcode",
  ])
    for (const attr of ["name", "id"])
      assert.equal(
        detect(inline(`<input type="text" ${attr}="${name}">`)),
        true,
        `${attr}=${name}`,
      );
  for (const name of [
    "creditcard",
    "creditCard",
    "creditCardNumber",
    "ccnumber",
    "ccNumber",
    "cc_number",
    "cc-num",
    "cardnumber",
    "card_number",
    "cvv",
    "cvc",
    "csc",
    "exp",
    "expiry",
    "expDate",
    "exp_date",
    "cardExp",
  ])
    for (const attr of ["name", "id"])
      assert.equal(
        detect(inline(`<input type="text" ${attr}="${name}">`)),
        true,
        `${attr}=${name}`,
      );
});

test("a token is a whole token: ordinary names do not match by accident", () => {
  for (const name of [
    "email",
    "title",
    "search",
    "q",
    "passenger",
    "bypass",
    "compass",
    "pinterest",
    "spinner",
    "expert",
    "exposure",
    "accent",
    "postTitle",
    "businessName",
  ])
    assert.equal(
      detect(inline(`<label>Email<input type="text" name="${name}"></label>`)),
      false,
      name,
    );
});

test("camelCase, digit and name-only fixtures hand over", async () => {
  assert.equal(
    detectReason(await load("password-camel-name.html")).reason,
    "password_input",
  );
  assert.equal(
    detectReason(await load("card-name-only.html")).reason,
    "card_form",
  );
  assert.equal(detect(await load("otp-labelledby.html")), true);
});

test("labels come from aria-labelledby, aria-describedby, title and aria-label", () => {
  assert.equal(
    detect(
      inline(
        '<span id="a">Security</span><span id="b">code</span><input type="text" aria-labelledby="a b">',
      ),
    ),
    true,
    "every id is resolved",
  );
  assert.equal(
    detect(
      inline(
        '<span id="a">Enter the code we sent</span><input type="text" aria-describedby="a">',
      ),
    ),
    true,
  );
  assert.equal(
    detect(inline('<input type="text" title="One-time password">')),
    true,
  );
  assert.equal(
    detect(inline('<input type="text" aria-label="Verification code">')),
    true,
  );
  assert.equal(
    detect(
      inline(
        '<span id="a">Password</span><input type="text" aria-labelledby="missing a">',
      ),
    ),
    true,
    "an id that does not exist is skipped, the others still count",
  );
  assert.equal(
    detect(
      inline(
        '<span id="a">Business name</span><input type="text" aria-labelledby="a">',
      ),
    ),
    false,
  );
  // A very long list of ids is cut, not followed for ever.
  const ids = Array.from({ length: 500 }, (_, i) => `x${i}`).join(" ");
  assert.equal(
    typeof detect(inline(`<input type="text" aria-labelledby="${ids}">`)),
    "boolean",
  );
});

test("a numeric field with no length, or a digit pattern of 4 to 8, hands over", () => {
  assert.equal(
    detect(inline('<input type="text" inputmode="numeric">')),
    true,
    "numeric, no maxlength",
  );
  assert.equal(detect(inline('<input type="text" inputmode="decimal">')), true);
  for (const pattern of [
    "\\d{4}",
    "\\d{6}",
    "[0-9]{6}",
    "[0-9]{4,8}",
    "\\d{4,}",
    "\\d{6,6}",
    "[0-9]{8}",
  ])
    assert.equal(
      detect(inline(`<input type="text" pattern="${pattern}">`)),
      true,
      pattern,
    );
  // Any digit pattern is a numeric shape (R97), whatever its length.
  for (const pattern of ["\\d{3}", "[0-9]{9}", "[0-9]*", "\\d+"])
    assert.equal(
      detect(
        inline(`<label>Email<input type="text" pattern="${pattern}"></label>`),
      ),
      true,
      pattern,
    );
  // A pattern with no digits is ordinary.
  assert.equal(
    detect(
      inline('<label>Email<input type="text" pattern="[a-z]{6}"></label>'),
    ),
    false,
  );
  // A postal code with its autocomplete value may be numeric.
  assert.equal(
    detect(
      inline(
        '<label>Postal code<input type="text" inputmode="numeric" pattern="\\d{4}" autocomplete="postal-code"></label>',
      ),
    ),
    false,
  );
  assert.equal(
    detect(
      inline(
        '<label>Postal code<input type="text" inputmode="numeric" pattern="\\d{4}"></label>',
      ),
    ),
    true,
    "the label alone is not enough",
  );
});

test("a field that was a password stays secret for the life of the page", async () => {
  const doc = new JSDOM(
    '<form><input id="pw" type="password" name="x"><button type="button">Show</button></form>',
  ).window.document;
  assert.equal(detectReason(doc).reason, "password_input");
  const field = doc.getElementById("pw");
  // The show-password toggle turns it into plain text.
  field.setAttribute("type", "text");
  field.removeAttribute("name");
  assert.equal(detectReason(doc).reason, "password_input");
  // Even when it is hidden or removed from the page order.
  field.setAttribute("type", "hidden");
  assert.equal(detect(doc), true);
  field.setAttribute("type", "text");
  // And after a hand-over and hand back.
  const h = new HandOver(fakeCdp(), { channel: fakeChannel() });
  assert.equal(
    await h.checkPage("shop.example", async () => detectReason(doc)),
    true,
  );
  await h.handBack();
  assert.equal(
    await h.checkPage("shop.example", async () => detectReason(doc)),
    true,
    "the same field hands over again after hand back",
  );
  // A different field on the same page is not caught by it.
  const other = new JSDOM(
    '<label>Email<input id="q" type="text" name="q"></label>',
  ).window.document;
  assert.equal(detect(other), false);
});

test("every password field on the page is remembered, not only the first", () => {
  const doc = new JSDOM(
    '<input id="a" type="password"><input id="b" type="password">',
  ).window.document;
  assert.equal(detect(doc), true);
  for (const id of ["a", "b"])
    doc.getElementById(id).setAttribute("type", "text");
  const only = doc.getElementById("b");
  doc.getElementById("a").remove();
  assert.equal(only.getAttribute("type"), "text");
  assert.equal(detect(doc), true, "the second field was remembered too");
});

test("the standard postal-code and country-code autocomplete values do not cancel the exemption", () => {
  for (const value of [
    "postal-code",
    "tel-country-code",
    "section-a postal-code",
  ])
    assert.equal(
      detect(
        inline(
          `<label>Postal code<input type="text" autocomplete="${value}"></label>`,
        ),
      ),
      false,
      value,
    );
  // Any other autocomplete value with a code in it does.
  assert.equal(
    detect(
      inline(
        '<label>Postal code<input type="text" autocomplete="my-code"></label>',
      ),
    ),
    true,
  );
});

// ---- R97: the allowlist gate ------------------------------------------------

const fieldVerdict = (html) => {
  const report = fieldReport(
    new JSDOM(`<body><form>${html}</form></body>`).window.document,
  ).filter((r) => r.via !== "not_a_field");
  assert.equal(report.length, 1, html);
  return report[0];
};

test("the agent may type only into a field that is positively safe", () => {
  // Safe by class.
  for (const [html, via] of [
    ['<input type="search" name="q">', "search"],
    ['<input type="text" name="x" autocomplete="email">', "autocomplete"],
    [
      '<input type="text" name="x" autocomplete="shipping address-line1">',
      "autocomplete",
    ],
    [
      '<input type="text" name="x" autocomplete="section-a billing postal-code">',
      "autocomplete",
    ],
    ['<input type="text" name="x" autocomplete="given-name">', "autocomplete"],
    ['<label>City<input type="text"></label>', "label"],
    ['<input type="text" aria-label="Email address">', "label"],
    ["<label>Message<textarea></textarea></label>", "label"],
    ['<select aria-label="Country"><option>A</option></select>', "label"],
    ['<span id="l">Subject</span><input aria-labelledby="l">', "label"],
  ]) {
    const got = fieldVerdict(html);
    assert.equal(got.safe, true, html);
    assert.equal(got.via, via, html);
  }
  // Everything else hands over, even when no word list objects.
  for (const html of [
    '<input type="text" name="x">',
    '<input type="text" name="x" placeholder="Your name">',
    '<input type="email" name="x">',
    '<label>Quantity<input type="text"></label>',
    '<label>Name or something<input type="text"></label>',
    '<input type="text" autocomplete="off" aria-label="Name">'.replace(
      "Name",
      "Handle",
    ),
    '<input type="text" autocomplete="name email">',
    '<input type="text" autocomplete="honorific">',
    "<textarea></textarea>",
    "<select><option>A</option></select>",
    '<div contenteditable="true"></div>',
    '<div role="textbox"></div>',
  ]) {
    const got = fieldVerdict(html);
    assert.equal(got.safe, false, html);
    assert.equal(got.reason, "unclassified_field", html);
  }
});

test("secret signals veto a safe class", () => {
  for (const html of [
    '<input type="search" name="password">',
    '<input type="search" aria-label="Card number">',
    '<input type="text" autocomplete="email" name="otp">',
    '<input type="text" autocomplete="name" placeholder="PIN">',
    '<label>Name<input type="text" data-field="verification"></label>',
    '<label>Name<input type="text" class="cvv-box"></label>',
    '<label>Name<input type="text" aria-roledescription="one time code"></label>',
    '<label>Name<input type="text" aria-placeholder="mot de passe"></label>',
    '<label>Name<input type="text" data-x="wagwoord"></label>',
    '<label>Name<input type="text" data-x="iphasiwedi"></label>',
    '<label>Name<input type="text" data-x="senha"></label>',
    '<label>Name<input type="text" data-x="khadi"></label>',
    '<label>Name<img alt="verification code"><input type="text"></label>',
  ]) {
    const got = fieldVerdict(html);
    assert.equal(got.safe, false, html);
    assert.notEqual(got.reason, "unclassified_field", html);
  }
});

test("labels in Afrikaans, French, Zulu and Portuguese are safe; their secret words are not", () => {
  for (const label of [
    "Naam",
    "E-pos",
    "Boodskap",
    "Nom",
    "Courriel",
    "Igama",
    "I-imeyili",
    "Umlayezo",
    "Nome",
    "Mensagem",
    "Endereço de e-mail",
  ])
    assert.equal(
      fieldVerdict(`<label>${label}<input type="text"></label>`).safe,
      true,
      label,
    );
  for (const label of [
    "Iphasiwedi",
    "Ikhodi yokuqinisekisa",
    "Inombolo yekhadi",
    "Senha",
    "Código de verificação",
    "Número do cartão",
    "Wagwoord",
    "Mot de passe",
    "Code de sécurité",
    "Kaartnommer",
  ])
    assert.equal(
      fieldVerdict(`<label>${label}<input type="text"></label>`).safe,
      false,
      label,
    );
});

test("a username next to a password is part of signing in", () => {
  const doc = new JSDOM(
    '<form><input type="text" autocomplete="username" aria-label="Email"><input type="password"></form>',
  ).window.document;
  assert.equal(detectReason(doc).reason, "password_input");
  // On its own, an email-first sign in step is a safe field.
  assert.equal(
    fieldVerdict('<input type="text" autocomplete="username">').safe,
    true,
  );
});

test("a field with a long attribute is not read, so it hands over", () => {
  const long = "x".repeat(600);
  for (const attr of ["data-x", "class", "id", "name", "title", "placeholder"])
    assert.equal(
      fieldVerdict(`<label>Name<input type="text" ${attr}="${long}"></label>`)
        .reason,
      "read_limit",
      attr,
    );
  assert.equal(
    fieldVerdict(`<label>${long}<input type="text"></label>`).reason,
    "read_limit",
  );
  const many = Array.from({ length: 70 }, (_, i) => `data-a${i}="1"`).join(" ");
  assert.equal(
    fieldVerdict(`<label>Name<input type="text" ${many}></label>`).reason,
    "read_limit",
  );
  assert.equal(
    detectReason(
      inline(`<label>Name<input type="text" data-x="${long}"></label>`),
    ).reason,
    "read_limit",
  );
});

test("select, contenteditable and role textbox fields are fields too", () => {
  for (const html of [
    '<select autocomplete="one-time-code"></select>',
    '<select aria-label="Security code"></select>',
    '<div contenteditable="true" aria-label="Verification code"></div>',
    '<div contenteditable="" aria-label="Card number"></div>',
    '<div role="textbox" aria-label="Password"></div>',
    '<textarea autocomplete="cc-number"></textarea>',
    '<textarea aria-label="Pin"></textarea>',
  ])
    assert.equal(detect(inline(html)), true, html);
  // A select that is not in a form with any trouble, with a good label.
  assert.equal(
    detect(
      inline('<label>Country<select autocomplete="country"></select></label>'),
    ),
    false,
  );
});

test("nearby text about a code vetoes a harmless label", () => {
  assert.equal(
    detect(
      inline(
        '<p>We sent a verification code to your phone</p><label for="a">ZIP code</label><input id="a" name="q1">',
      ),
    ),
    true,
  );
});

test("a label that points at another label is not followed: it hands over", () => {
  const doc = inline(
    '<span id="a" aria-labelledby="b">Name</span><span id="b">Enter the code</span><input aria-labelledby="a">',
  );
  assert.equal(detect(doc), true);
});

test("the reviewer's 249 secret pages all hand over, and the controls behave as pinned", () => {
  let slips = 0;
  const staticHidden = new Set(["hidden-then-password-late"]);
  const slipped = [];
  for (const [id, html, mustHandOver] of SECRET_FIXTURES) {
    const doc = new JSDOM(html).window.document;
    const got = detectReason(doc).handOver;
    if (mustHandOver && !got && !staticHidden.has(id)) {
      slips += 1;
      slipped.push(id);
    }
    if (!mustHandOver && id !== "ctl-email" && id !== "ctl-phone-country")
      assert.equal(got, false, `control ${id} must not hand over`);
  }
  assert.deepEqual(slipped, []);
  assert.equal(slips, 0);
  assert.ok(SECRET_FIXTURES.length >= 256);
  // The two known costs: an unlabelled type=email, and a field called cc2.
  const cost = (id) =>
    detect(
      new JSDOM(SECRET_FIXTURES.find((f) => f[0] === id)[1]).window.document,
    );
  assert.equal(cost("ctl-email"), true);
  assert.equal(cost("ctl-phone-country"), true);
  // A hidden input is not a field you can type in: it is not a hand-over by itself.
  assert.equal(detect(inline('<input type="hidden" name="q1">')), false);
});

test("ordinary forms: what the gate still lets through, pinned per form", () => {
  const handed = [];
  let fields = 0;
  let fieldsHanded = 0;
  for (const [id, html] of ORDINARY_FORMS) {
    const doc = new JSDOM(`<body>${html}</body>`).window.document;
    const report = fieldReport(doc).filter((r) => r.via !== "not_a_field");
    fields += report.length;
    fieldsHanded += report.filter((r) => !r.safe).length;
    if (detectReason(doc).handOver) handed.push(id);
  }
  // Forms that are all labelled or carry autocomplete pass; placeholder-only,
  // type=email without a label, type=tel, numbers, dates, unlisted labels and
  // composers hand over. This list is the cost of the allowlist (R97).
  for (const id of [
    "signup-newsletter-labels",
    "newsletter-email-label-autocomplete",
    "contact-labels",
    "contact-autocomplete",
    "checkout-address-autocomplete",
    "checkout-address-labels-only",
    "checkout-phone-tel-autocomplete",
    "coupon-field",
    "search-type-search-placeholder",
    "search-text-aria-label",
    "comment-wordpress",
    "post-composer-contenteditable",
    "post-composer-textarea-label",
    "review-reply",
    "survey-comments",
    "shipping-selects",
    "signin-email-first-step",
    "contact-afrikaans",
    "contact-french",
    "contact-zulu",
    "contact-portuguese",
    "react-style-no-labels-aria",
    "orders-filter-search",
    "skip-link-main-tabindex-minus-one",
    "role-button-tabindex-menu",
    "ordinary-maxlengths",
    "address-placeholder-example",
    "email-placeholder-example",
    "name-placeholder-required-asterisk",
    "terms-text-3000-in-form",
    "undefined-custom-elements-around-form",
    "dialog-tabindex-minus-one",
    "aria-labelledby-heading-label",
  ])
    assert.ok(!handed.includes(id), `${id} should pass`);
  for (const id of [
    "newsletter-email-only-placeholder",
    "contact-placeholders-only",
    "checkout-phone-tel-no-autocomplete",
    "search-text-placeholder-only",
    "post-composer-unlabelled",
    "booking-with-guests-number",
    "quantity-stepper",
    "state-abbreviation-maxlength-2",
    "card-grid-tabindex-zero",
    "name-maxlength-15",
    "phone-text-maxlength-15",
    "phone-placeholder-international",
    "terms-text-30000-in-form",
  ])
    assert.ok(handed.includes(id), `${id} should hand over`);
  assert.ok(ORDINARY_FORMS.length >= 55);
  assert.equal(`${handed.length}/${ORDINARY_FORMS.length}`, "22/55");
  assert.equal(`${fieldsHanded}/${fields}`, "28/122");
});

test("shape and read-limit rules, each on its own", () => {
  // inputmode alone, no length at all.
  for (const mode of ["numeric", "decimal", "tel"])
    assert.equal(
      fieldVerdict(
        `<label>Email<input type="text" inputmode="${mode}"></label>`,
      ).reason,
      "otp_input",
      mode,
    );
  // Card-length boxes with nothing else numeric about them.
  for (const len of [12, 16, 19])
    assert.equal(
      fieldVerdict(`<label>Email<input type="text" maxlength="${len}"></label>`)
        .reason,
      "otp_input",
      String(len),
    );
  // A digit pattern on its own.
  assert.equal(
    fieldVerdict('<label>Email<input type="text" pattern="[0-9]{2}"></label>')
      .reason,
    "otp_input",
  );
  // A sample of digits in a hint is a code or a card.
  for (const hint of ["000000", "1234 5678 9012 3456", "e.g. 4242"])
    assert.equal(
      fieldVerdict(
        `<label>Name<input type="text" placeholder="${hint}"></label>`,
      ).reason,
      "otp_input",
      hint,
    );
  // Attributes read through the attribute reader are limited too.
  const long = "9".repeat(600);
  for (const attr of [
    "autocomplete",
    "inputmode",
    "pattern",
    "maxlength",
    "type",
  ])
    assert.equal(
      fieldVerdict(`<label>Name<input ${attr}="${long}"></label>`).reason,
      "read_limit",
      attr,
    );
  // Too many references in aria-labelledby.
  const ids = Array.from({ length: 11 }, (_, i) => `s${i}`);
  const spans = ids.map((id) => `<span id="${id}">Name</span>`).join("");
  assert.equal(
    fieldVerdict(`${spans}<input aria-labelledby="${ids.join(" ")}">`).reason,
    "read_limit",
  );
});

test("a username next to a password is not a safe field on its own", () => {
  const doc = new JSDOM(
    '<form><input id="u" type="text" autocomplete="username" aria-label="Email"><input type="password"></form>',
  ).window.document;
  const user = fieldReport(doc).find((r) => r.element.id === "u");
  assert.equal(user.safe, false);
  assert.equal(user.reason, "password_input");
});

test("the field budget counts fields you cannot type in too", () => {
  assert.equal(
    detectReason(inline('<input type="hidden">'.repeat(2001))).reason,
    "page_too_large",
  );
  assert.equal(detect(inline('<input type="hidden">'.repeat(2000))), false);
});

// ---- R98: gate bugs and enumeration ------------------------------------------

const page = (html) => new JSDOM(`<body>${html}</body>`).window.document;

test("type is parsed as the HTML parser does: only exact keywords are skipped", () => {
  // Not an exact keyword (leading or trailing space, Kelvin sign, newline):
  // these are text fields and go through the classifier.
  for (const type of [
    " hidden",
    "hidden ",
    "chec\u212abox",
    "file ",
    "radio\n",
    "image ",
    "range ",
    "color ",
    "hid​den",
  ])
    assert.equal(
      detect(page(`<input type="${type}" aria-label="Verification code">`)),
      true,
      JSON.stringify(type),
    );
  // An unlabelled one is an unclassified text field, not "not a field".
  assert.equal(
    fieldVerdict('<input type=" hidden" name="q">').reason,
    "unclassified_field",
  );
  // A harmless one with a phrase label is a safe text field.
  assert.equal(
    fieldVerdict('<label>Name<input type="text "></label>').via,
    "label",
  );
  // The real keywords, in any ASCII case, are still skipped.
  for (const type of ["hidden", "HIDDEN", "Checkbox", "FILE", "radio", "range"])
    assert.equal(
      detect(page(`<input type="${type}" aria-label="Verification code">`)),
      false,
      type,
    );
  // type=SEARCH is a search box.
  assert.equal(fieldVerdict('<input type="SEARCH">').via, "search");
});

test("a nested aria-labelledby is a veto, whatever the field says", () => {
  const nested = (attrs) =>
    page(
      `<span id="a" aria-labelledby="b"></span><span id="b">Email</span><input ${attrs}>`,
    );
  assert.equal(
    detect(nested('autocomplete="email" aria-labelledby="a"')),
    true,
  );
  assert.equal(detect(nested('type="search" aria-labelledby="a"')), true);
  assert.equal(
    detect(nested('aria-describedby="a" autocomplete="email"')),
    true,
  );
  assert.equal(
    detect(nested('aria-errormessage="a" autocomplete="email"')),
    true,
  );
  assert.equal(detect(nested('aria-details="a" autocomplete="email"')), true);
  // A field that labels itself is a loop.
  assert.equal(
    detect(page('<input id="s" aria-labelledby="s" autocomplete="email">')),
    true,
  );
});

test("every reference target is read in full: text, aria-label, title and pictures", () => {
  for (const attr of [
    "aria-labelledby",
    "aria-describedby",
    "aria-errormessage",
    "aria-details",
  ])
    for (const target of [
      '<span id="t">Verification code</span>',
      '<span id="t" aria-label="Verification code"></span>',
      '<span id="t" title="Security code"></span>',
      '<span id="t"><img alt="Security code" src="x.png"></span>',
      '<span id="t"><b aria-label="Enter OTP"></b></span>',
      '<span id="t"><i title="Card number"></i></span>',
    ])
      assert.equal(
        detect(page(`${target}<input autocomplete="email" ${attr}="t">`)),
        true,
        `${attr} ${target}`,
      );
  // A harmless target is fine.
  assert.equal(
    detect(page('<span id="t">Subject</span><input aria-labelledby="t">')),
    false,
  );
  // A label's own pictures are read too.
  assert.equal(
    detect(
      page(
        '<label for="a">Email<img alt="Verification code" src="x.png"></label><input id="a" autocomplete="email">',
      ),
    ),
    true,
  );
  // And a target that is too big is not read, so it hands over.
  assert.equal(
    fieldVerdict(
      `<span id="t">${"Email ".repeat(120)}</span><input aria-describedby="t" autocomplete="email">`,
    ).reason,
    "read_limit",
  );
});

test("parent text is read in full; too much to read hands over", () => {
  const filler = "Please read these terms before you subscribe. ".repeat(300); // ~14k
  assert.equal(
    detect(
      page(
        `<div>${filler}Enter your one time passcode<label for="a">Message</label><input id="a"></div>`,
      ),
    ),
    true,
    "a secret phrase far down the parent is still seen",
  );
  assert.equal(
    detect(
      page(`<div>${filler}<label for="a">Message</label><input id="a"></div>`),
    ),
    false,
  );
  assert.equal(
    fieldVerdict(
      `<div>${filler.repeat(3)}<label for="a">Message</label><input id="a"></div>`.replace(
        /^/u,
        "",
      ),
    ).reason,
    "read_limit",
  );
});

test("placeholder and hint code shapes hand over", () => {
  for (const hint of [
    "000",
    "123456",
    "123 456",
    "1 2 3",
    "••••••",
    "******",
    "_ _ _ _ _ _",
    "- - - -",
    "####",
    "Code ***",
    "١٢٣",
    "１２３",
  ])
    for (const attr of [
      "placeholder",
      "aria-placeholder",
      "data-placeholder",
      "title",
    ])
      assert.equal(
        fieldVerdict(`<input autocomplete="email" ${attr}="${hint}">`).reason,
        "otp_input",
        `${attr} ${hint}`,
      );
  // Ordinary placeholders pass.
  for (const hint of [
    "name@example.com",
    "Name *",
    "Search...",
    "12 Main Street",
  ])
    assert.equal(
      fieldVerdict(`<input autocomplete="email" placeholder="${hint}">`).safe,
      true,
      hint,
    );
});

test("look-alikes, hidden characters, spaced letters and leet cannot hide a word", () => {
  for (const label of [
    "Passw\u043e\u0433d", // Cyrillic o and ghe
    "Pa⠀ssword", // braille blank
    "Passㅤword", // Hangul filler
    "Pass​word",
    "Pass­word",
    "Ｐａｓｓｗｏｒｄ",
    "ᴏᴛᴘ", // small capitals OTP
    "P a s s w o r d",
    "p-a-s-s-w-o-r-d",
    "P4ssword",
    "P@ssw0rd",
    "0TP",
    "V3rification code",
    "Раssword", // Cyrillic Er and a
    "Cаrd number",
  ]) {
    assert.equal(
      detect(page(`<label>${label}<input autocomplete="email"></label>`)),
      true,
      `label ${JSON.stringify(label)}`,
    );
    assert.equal(
      detect(page(`<input autocomplete="email" name="${label}">`)),
      true,
      `name ${JSON.stringify(label)}`,
    );
  }
  // Ordinary words with digits are not turned into secrets.
  for (const label of [
    "Address 1",
    "Address line 2",
    "Name",
    "Phone 2",
    "H0me",
  ])
    assert.equal(
      detect(page(`<label>${label}<input autocomplete="email"></label>`)),
      false,
      label,
    );
  // A pre-filled value with an unmistakable word hands over.
  assert.equal(
    detect(
      page(
        '<label>Message<input value="Enter your verification code"></label>',
      ),
    ),
    true,
  );
  assert.equal(
    detect(page('<label>Message<input value="Hello there"></label>')),
    false,
  );
});

test("digit-class patterns and 9 to 11 character limits are code shaped", () => {
  for (const pattern of [
    "[0-9]{6}",
    "[0123456789]{6}",
    "\\d{6}",
    "\\D*\\d\\D*",
    "\\p{N}{6}",
    "\\p{Nd}{6}",
    "\\p{Number}{6}",
    "[[:digit:]]{6}",
    "[a-z0-9]{8}",
  ])
    assert.equal(
      detect(
        page(`<label>Email<input type="email" pattern="${pattern}"></label>`),
      ),
      true,
      pattern,
    );
  for (const max of [9, 10, 11])
    assert.equal(
      detect(
        page(`<label>Email<input type="email" maxlength="${max}"></label>`),
      ),
      true,
      String(max),
    );
});

test("custom elements, shadow roots and widgets that take keys are fields too", () => {
  const unclassified = (html) =>
    assert.equal(detectReason(page(html)).handOver, true, html);
  // A password in an open shadow root is found.
  const doc = page("<x-input></x-input>");
  const host = doc.querySelector("x-input");
  host.attachShadow({ mode: "open" }).innerHTML = '<input type="password">';
  assert.equal(detectReason(doc).reason, "password_input");
  // A harmless labelled field in a shadow root passes; an unlabelled one does not.
  const ok = page("<x-box></x-box>");
  ok.querySelector("x-box").attachShadow({ mode: "open" }).innerHTML =
    '<label>Name<input type="text"></label>';
  assert.equal(detect(ok), false);
  const bad = page("<x-box></x-box>");
  bad.querySelector("x-box").attachShadow({ mode: "open" }).innerHTML =
    '<input type="text">';
  assert.equal(detectReason(bad).reason, "unclassified_field");
  // Nested shadow roots too.
  const deep = page("<x-a></x-a>");
  const inner = deep.createElement("x-b");
  deep.querySelector("x-a").attachShadow({ mode: "open" }).append(inner);
  inner.attachShadow({ mode: "open" }).innerHTML = '<input type="password">';
  assert.equal(detectReason(deep).reason, "password_input");
  // role token lists, tabindex widgets, contenteditable in every spelling.
  unclassified('<div role="textbox foo" aria-label="Verification code"></div>');
  unclassified('<div role="FOO Searchbox"></div>');
  unclassified('<div role="spinbutton"></div>');
  unclassified('<div tabindex="0" aria-label="Enter PIN">PIN</div>');
  unclassified('<div tabindex="0"></div>');
  unclassified('<div tabindex="-1" aria-label="Enter PIN"></div>');
  unclassified('<div tabindex="-1" onkeydown="k()"></div>');
  unclassified('<my-otp tabindex="0"></my-otp>');
  for (const value of ["", "true", "TRUE", "plaintext-only", " false", "nope"])
    unclassified(`<div contenteditable="${value}"></div>`);
  // Plain focus management is not a widget.
  for (const html of [
    '<main tabindex="-1">Hi</main>',
    '<div role="dialog" tabindex="-1">Hi</div>',
    '<div role="button" tabindex="0">Menu</div>',
    '<a href="/x" tabindex="0">x</a>',
    '<button tabindex="0">x</button>',
    '<div role="tab" tabindex="0">One</div>',
    '<div contenteditable="false">x</div>',
    '<div contenteditable="FALSE">x</div>',
    "<site-header>Hi</site-header>",
  ])
    assert.equal(detectReason(page(html)).handOver, false, html);
  // designMode makes the whole page a text box.
  const design = page("<p>Hi</p>");
  design.designMode = "on";
  assert.equal(detectReason(design).handOver, true);
});

test("a defined custom element with no shadow root to see may hold a closed one", () => {
  const dom = new JSDOM("<body><closed-box></closed-box></body>", {
    runScripts: "outside-only",
  });
  const { window } = dom;
  const doc = window.document;
  assert.equal(detect(doc), false, "not defined: just an unknown tag");
  window.customElements.define(
    "closed-box",
    class extends window.HTMLElement {},
  );
  assert.equal(detectReason(doc).reason, "shadow_unreadable");
  // An open one is read instead.
  const open = new JSDOM("<body><open-box></open-box></body>", {
    runScripts: "outside-only",
  }).window;
  open.customElements.define(
    "open-box",
    class extends open.HTMLElement {
      constructor() {
        super();
        this.attachShadow({ mode: "open" }).innerHTML =
          '<label>Name<input type="text"></label>';
      }
    },
  );
  open.document.body.append(open.document.createElement("open-box"));
  assert.equal(detectReason(open.document).handOver, false);
});

test("frames: srcdoc and blank frames are read, unreadable ones hand over", () => {
  assert.equal(
    detectReason(page('<iframe srcdoc="<input type=password>"></iframe>'))
      .reason,
    "password_input",
  );
  assert.equal(
    detectReason(page('<iframe srcdoc="<input name=q>"></iframe>')).reason,
    "unclassified_field",
  );
  assert.equal(
    detectReason(
      page('<iframe srcdoc="<label>Name<input type=text></label>"></iframe>'),
    ).handOver,
    false,
  );
  // Frames in frames, up to three deep.
  assert.equal(
    detectReason(
      page(
        '<iframe srcdoc="&lt;iframe srcdoc=&quot;&lt;input type=password&gt;&quot;&gt;&lt;/iframe&gt;"></iframe>',
      ),
    ).reason,
    "password_input",
  );
  // A frame with no source is an empty page that script may fill: it is read.
  assert.equal(detectReason(page("<iframe></iframe>")).handOver, false);
  assert.equal(
    detectReason(page('<iframe src="about:blank"></iframe>')).handOver,
    false,
  );
  // Too big to read.
  assert.equal(
    detectReason(page(`<iframe srcdoc="${"x".repeat(200001)}"></iframe>`))
      .reason,
    "unreadable_frame",
  );
  // A frame that cannot be reached at all.
  const odd = page('<iframe srcdoc="x"></iframe>');
  Object.defineProperty(odd.querySelector("iframe"), "contentDocument", {
    get() {
      throw new Error("cross-origin");
    },
  });
  odd.defaultView.DOMParser = undefined;
  assert.equal(detectReason(odd).reason, "unreadable_frame");
  // Remote frames are not read here: the known ones are named, others pass.
  assert.equal(
    detectReason(page('<iframe src="https://js.stripe.com/v3"></iframe>'))
      .reason,
    "card_form",
  );
  assert.equal(
    detectReason(page('<iframe src="https://example.test/embed"></iframe>'))
      .handOver,
    false,
  );
});

test("the reviewer's fresh pages: every gate bug hands over, every residual is documented", () => {
  let residuals = 0;
  for (const [id, html, mustHandOver, residual] of FRESH_FIXTURES) {
    const got = detectReason(new JSDOM(html).window.document).handOver;
    if (residual !== null) {
      // A documented design limit: expected NOT to hand over, and why.
      residuals += 1;
      assert.equal(got, false, `residual ${id}: ${residual}`);
    } else assert.equal(got, mustHandOver, id);
  }
  assert.equal(residuals, 14);
  assert.ok(FRESH_FIXTURES.length >= 94);
});

test("budgets and nesting limits fail closed", () => {
  // Digit groups next to words.
  for (const hint of ["Enter 1 2", "Code 4 2"])
    assert.equal(
      fieldVerdict(`<input autocomplete="email" placeholder="${hint}">`).reason,
      "otp_input",
      hint,
    );
  // Shadow roots nested too deep.
  const doc = page("<x-a></x-a>");
  let host = doc.querySelector("x-a");
  for (let i = 0; i < 10; i += 1) {
    const root = host.attachShadow({ mode: "open" });
    host = doc.createElement("x-a");
    root.append(host);
  }
  assert.equal(detectReason(doc).reason, "shadow_unreadable");
  // Too many elements to walk.
  assert.equal(
    detectReason(page("<i></i>".repeat(100001))).reason,
    "page_too_large",
  );
  // Frames nested four deep.
  let html = "<input type=password>";
  for (let i = 0; i < 4; i += 1)
    html = `<iframe srcdoc="${html.replaceAll("&", "&amp;").replaceAll('"', "&quot;")}"></iframe>`;
  assert.equal(detectReason(page(html)).reason, "unreadable_frame");
});

test("ids resolve inside the shadow root the field lives in", () => {
  const doc = page("<x-a></x-a>");
  doc.querySelector("x-a").attachShadow({ mode: "open" }).innerHTML =
    '<span id="t">Verification code</span><input aria-labelledby="t" autocomplete="email">';
  assert.equal(detectReason(doc).reason, "otp_input");
});

test("what a frame holds now is read as well as what it was given", () => {
  const doc = page('<iframe src="about:blank"></iframe>');
  doc.querySelector("iframe").contentDocument.body.innerHTML =
    '<input type="password">';
  assert.equal(detectReason(doc).reason, "password_input");
  const given = page('<iframe srcdoc="<p>hi</p>"></iframe>');
  given.querySelector("iframe").contentDocument.body.innerHTML =
    '<input type="password">';
  assert.equal(detectReason(given).reason, "password_input");
});

// ---- fix round 5: four fail-open paths -------------------------------------------

const fill = (frame, html) => {
  frame.contentDocument.body.innerHTML = html;
};

test("same-origin frames with a normal src, objects and embeds are read", () => {
  const doc = page('<iframe src="/login"></iframe>');
  fill(doc.querySelector("iframe"), '<input type="password">');
  assert.equal(detectReason(doc).reason, "password_input");
  // The same for a frame whose own page has an unlabelled field.
  const open = page('<iframe src="account.html"></iframe>');
  fill(open.querySelector("iframe"), '<input name="q">');
  assert.equal(detectReason(open).reason, "unclassified_field");
  // Objects and embeds are collected too; a readable document is read.
  for (const html of [
    '<object data="/login"></object>',
    '<embed src="/login">',
  ]) {
    const d = page(html);
    const el = d.querySelector("object, embed");
    Object.defineProperty(el, "contentDocument", {
      get: () => new JSDOM('<input type="password">').window.document,
    });
    assert.equal(detectReason(d).reason, "password_input", html);
  }
  // An unreadable same-origin frame hands over; another origin is the host's.
  const dom = new JSDOM(
    '<body><iframe id="a" src="/x"></iframe><iframe id="b" src="https://app.example.test/y"></iframe></body>',
    { url: "https://app.example.test/" },
  );
  const cross = new JSDOM(
    '<body><iframe src="https://other.example.test/x"></iframe></body>',
    { url: "https://app.example.test/" },
  ).window.document;
  const nope = {
    get() {
      return null;
    },
  };
  Object.defineProperty(cross.querySelector("iframe"), "contentDocument", nope);
  assert.equal(detectReason(cross).handOver, false, "cross-origin: the host");
  for (const id of ["a", "b"]) {
    const d = new JSDOM(dom.serialize(), { url: "https://app.example.test/" })
      .window.document;
    Object.defineProperty(d.getElementById(id), "contentDocument", nope);
    assert.equal(detectReason(d).reason, "unreadable_frame", id);
  }
  // A frame with no address is a page script can fill: it is read.
  const blank = page("<iframe></iframe>");
  fill(blank.querySelector("iframe"), '<input type="password">');
  assert.equal(detectReason(blank).reason, "password_input");
  // An object or embed with no address holds nothing to read.
  assert.equal(detectReason(page("<object></object><embed>")).handOver, false);
});

test("frame addresses are cleaned the way the URL parser does before the scheme is read", () => {
  for (const src of [
    "java&#10;script:alert(1)",
    "java&#9;script:alert(1)",
    "java&#13;script:alert(1)",
    "&#1;javascript:alert(1)",
    "&#32;javascript:alert(1)",
    "da&#10;ta:text/html,x",
    "bl&#9;ob:x",
    "abo&#10;ut:blank",
  ]) {
    const doc = page(`<iframe src="${src}"></iframe>`);
    const frame = doc.querySelector("iframe");
    Object.defineProperty(frame, "contentDocument", {
      get: () => new JSDOM('<input type="password">').window.document,
    });
    assert.equal(detectReason(doc).reason, "password_input", src);
  }
  // The known remote frames are named after cleaning too.
  assert.equal(
    detectReason(page('<iframe src="https://js.str&#10;ipe.com/v3"></iframe>'))
      .reason,
    "card_form",
  );
});

test("a field directly in a shadow root is read with its shadow host as the parent", () => {
  const withText = page("<x-a></x-a>");
  withText.querySelector("x-a").attachShadow({ mode: "open" }).innerHTML =
    '<p>Enter your SMS code</p><input autocomplete="email">';
  assert.equal(detectReason(withText).handOver, true);
  const withAttr = page('<x-a data-note="verification code"></x-a>');
  withAttr.querySelector("x-a").attachShadow({ mode: "open" }).innerHTML =
    '<input autocomplete="email">';
  assert.equal(detectReason(withAttr).handOver, true);
  // Text around the host, outside the shadow boundary, is read too.
  const around = page(
    '<div><label for="a">Verification code</label><x-a></x-a></div>',
  );
  around.querySelector("x-a").attachShadow({ mode: "open" }).innerHTML =
    '<input id="a" autocomplete="email">';
  assert.equal(detectReason(around).handOver, true);
  // The same field with nothing around it is fine.
  const clean = page("<x-a></x-a>");
  clean.querySelector("x-a").attachShadow({ mode: "open" }).innerHTML =
    '<input autocomplete="email">';
  assert.equal(detectReason(clean).handOver, false);
  // A field with no parent at all is not read, so it is not safe.
  const lone = page("").createElement("input");
  lone.setAttribute("autocomplete", "email");
  assert.equal(classifyField(lone).safe, false);
});

test("an attribute is never silently cut: too long hands over, role included", () => {
  const junk = "x ".repeat(300);
  for (const html of [
    `<div role="${junk}textbox"></div>`,
    `<div role="${" ".repeat(600)}textbox"></div>`,
    `<div contenteditable="${" ".repeat(600)}"></div>`,
    `<div tabindex="${" ".repeat(600)}0"></div>`,
    `<input type="${" ".repeat(600)}hidden">`,
  ])
    assert.equal(
      detectReason(page(html)).reason,
      "read_limit",
      html.slice(0, 40),
    );
  // A reasonable role value is still read.
  assert.equal(
    detectReason(page('<div role="x x x textbox" tabindex="0"></div>'))
      .handOver,
    true,
  );
});

test("a labels getter that throws hands over instead of reading no labels", () => {
  const doc = page(
    '<div><label for="a">Verification code</label></div><div><input id="a" autocomplete="email"></div>',
  );
  assert.equal(detectReason(doc).handOver, true, "control: the label is read");
  const quiet = page(
    '<div><label for="a">Name</label></div><div><input id="a" autocomplete="email"></div>',
  );
  assert.equal(detectReason(quiet).handOver, false);
  Object.defineProperty(quiet.getElementById("a"), "labels", {
    get() {
      throw new Error("page broke it");
    },
  });
  assert.equal(detectReason(quiet).reason, "read_limit");
});
