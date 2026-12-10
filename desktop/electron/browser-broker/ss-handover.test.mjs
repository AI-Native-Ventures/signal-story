import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { detect, detectReason, HandOver } from "./ss-handover.mjs";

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
  for (const label of ["Search", "Post title", "Business name", "Quantity"])
    assert.equal(
      detect(inline(`<label>${label}<input type="text"></label>`)),
      false,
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

test("single-character boxes: four or more in one form hand over, three do not", () => {
  const many = (n, attrs = "") =>
    `<form>${Array.from({ length: n }, () => `<input type="text" maxlength="1" ${attrs}>`).join("")}</form>`;
  for (const n of [4, 5, 6, 8, 12]) {
    assert.equal(detect(inline(many(n))), true, `${n} plain boxes`);
    assert.equal(
      detect(inline(many(n, 'type="tel" inputmode="numeric"'))),
      true,
      `${n} numeric boxes`,
    );
  }
  assert.equal(detect(inline(many(3))), false);
  // Boxes in two different forms do not add up.
  assert.equal(detect(inline(`${many(3)}${many(3)}`)), false);
  // Boxes with no form at all count together.
  assert.equal(
    detect(
      inline(
        '<input maxlength="1"><input maxlength="1"><input maxlength="1"><input maxlength="1">',
      ),
    ),
    true,
  );
  // A checkbox or hidden input with maxlength is not a box.
  assert.equal(
    detect(
      inline(`<form>${'<input type="hidden" maxlength="1">'.repeat(6)}</form>`),
    ),
    false,
  );
});

test("an unlabelled numeric box of four to eight digits hands over", () => {
  for (const len of [4, 6, 8])
    assert.equal(
      detect(
        inline(`<input type="text" inputmode="numeric" maxlength="${len}">`),
      ),
      true,
      String(len),
    );
  for (const len of [3, 9, 20])
    assert.equal(
      detect(
        inline(`<input type="text" inputmode="numeric" maxlength="${len}">`),
      ),
      false,
      String(len),
    );
  assert.equal(
    detect(
      inline(
        '<label>Postal code<input type="text" inputmode="numeric" maxlength="4"></label>',
      ),
    ),
    false,
    "a named benign field",
  );
});

test("the page-size budget counts only boxes you can type in", async () => {
  const got = detectReason(await load("many-checkboxes.html"));
  assert.equal(got.handOver, false, "600 checkboxes are not a hand-over");
  const typed = '<input type="text" name="q">'.repeat(501);
  assert.equal(detectReason(inline(typed)).reason, "page_too_large");
  assert.equal(
    detect(inline('<input type="text" name="q">'.repeat(500))),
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
  for (const attrs of [
    'name="postal_code"',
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
  // No label at all, only an aria-label: not exempt.
  assert.equal(
    detect(inline('<input type="text" aria-label="Postal code">')),
    true,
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
      detect(inline(`<input type="text" name="${name}">`)),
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
  for (const pattern of ["\\d{3}", "[0-9]{9}", "[0-9]*", "\\d+", "[a-z]{6}"])
    assert.equal(
      detect(inline(`<input type="text" pattern="${pattern}">`)),
      false,
      pattern,
    );
  // A length that is clearly not a code stays quiet.
  assert.equal(
    detect(inline('<input type="text" inputmode="numeric" maxlength="12">')),
    false,
  );
  // The exact postal code label still lets a numeric box through.
  assert.equal(
    detect(
      inline(
        '<label>Postal code<input type="text" inputmode="numeric" pattern="\\d{4}"></label>',
      ),
    ),
    false,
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
  const other = new JSDOM('<input id="q" type="text" name="q">').window
    .document;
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
