import { isCredentialField } from "./classifier.mjs";

/**
 * Hand-over (P6-T30). When a page asks for a password, a one-time code, a robot
 * check or a card, the tab belongs to the person. From that moment no
 * screenshot, no page text and no keystroke may reach the agent until an admin
 * taps Hand back.
 *
 * Two parts:
 *   detect / detectReason  pure page checks over a DOM document. They fail
 *                          closed: anything unreadable is a hand-over.
 *   HandOver               the gate between the browser channel and the agent.
 *                          The agent only ever holds `agentApi`; begin and
 *                          handBack belong to the host.
 */

const MAX_INPUTS = 500;
const MAX_FRAMES = 200;
// Hard ceiling on all fields read at all (label lookup is the costly part).
const MAX_FIELDS = 2000;
const MAX_TEXT = 100;

export class HandOverError extends Error {
  constructor() {
    super("hand_over_active");
    this.name = "HandOverError";
    this.code = "hand_over_active";
  }
}

const CAPTCHA_CONTAINERS = ".g-recaptcha, .h-captcha, .cf-turnstile";
// Label rules run on folded text (accents removed, lower case) of every field
// you can type in, not only after Colony's credential check. English, French,
// Afrikaans, Spanish and German words; when in doubt, hand over.
const W = "(?<![\\p{L}\\p{N}])";
const E = "(?![\\p{L}\\p{N}])";
const OTP_STRONG = new RegExp(
  `${W}(?:one[- ]time|eenmalig\\p{L}*|einmal\\p{L}*|usage unique|otp|2fa|two[- ]factor|authenticat\\p{L}*|verif\\p{L}*|sms|secur\\p{L}*|sekuriteit\\p{L}*|seguridad)${E}|\\p{L}*(?:verifikasie|verification|verificacion)\\p{L}*`,
  "u",
);
const OTP_CODE = new RegExp(
  `(?:${W}(?:pin|token|passcode)${E}|\\p{L}*(?:code|kode|codigo|codice)${E})`,
  "u",
);
const NOT_A_SECRET = new RegExp(
  `${W}(?:post|postal|zip|area|country|dial|promo|coupon|discount|voucher)\\p{L}*`,
  "u",
);
const PASSWORD_NAME = new RegExp(
  `${W}(?:pass(?:word|wort|wd|phrase)?|pwd|wagwoord|wachtwoord|mot de passe|contrasena|senha)${E}`,
  "u",
);
const CARD_NAME = new RegExp(
  `${W}(?:\\p{L}*(?:kaart|karte)|card|carte|tarjeta|cvv2?|cvc2?|csc|cvn|expir\\p{L}*|mm ?/ ?yy|iban|routing number|account number|sort code)`,
  "u",
);
const SKIP_TYPES = new Set([
  "hidden",
  "button",
  "submit",
  "reset",
  "image",
  "checkbox",
  "radio",
  "file",
  "range",
  "color",
]);
const NUMERIC_HINT = /^(?:numeric|decimal|tel)$/iu;
const DIGIT_PATTERN = /\\d|\[0-9\]/u;
const BOX_RUN = 4;
const NUMERIC_BOX_MIN = 4;
const NUMERIC_BOX_MAX = 8;
const OTP_AUTOCOMPLETE = "one-time-code";
const PASSWORD_AUTOCOMPLETE = new Set(["current-password", "new-password"]);

const verdict = (reason) => ({ handOver: true, reason });
const CLEAR = Object.freeze({ handOver: false, reason: null });

function frameKind(src) {
  let url;
  try {
    url = new URL(src);
  } catch {
    return null;
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") return null;
  const host = url.hostname.toLowerCase();
  const path = url.pathname;
  if (
    (host === "www.google.com" ||
      host === "google.com" ||
      host === "www.recaptcha.net" ||
      host === "recaptcha.net") &&
    path.startsWith("/recaptcha/")
  )
    return "robot_check";
  if (host === "hcaptcha.com" || host.endsWith(".hcaptcha.com"))
    return "robot_check";
  if (host === "challenges.cloudflare.com") return "robot_check";
  if (
    host === "js.stripe.com" ||
    host === "checkout.stripe.com" ||
    host === "www.paypal.com"
  )
    return "card_form";
  return null;
}

function labelText(input) {
  const parts = [
    input.getAttribute("aria-label"),
    input.getAttribute("name"),
    input.getAttribute("id"),
    input.getAttribute("placeholder"),
  ];
  try {
    for (const label of input.labels ?? []) parts.push(label.textContent);
  } catch {
    // A label list that cannot be read adds nothing; the other names still count.
  }
  return parts.filter((p) => typeof p === "string" && p.length > 0).join(" ");
}

function fold(text) {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

function isTextLike(input) {
  return !SKIP_TYPES.has((input.getAttribute("type") ?? "text").toLowerCase());
}

function maxLengthOf(input) {
  const n = Number.parseInt(input.getAttribute("maxlength") ?? "", 10);
  return Number.isInteger(n) ? n : null;
}

function looksNumeric(input) {
  const type = (input.getAttribute("type") ?? "text").toLowerCase();
  const pattern = input.getAttribute("pattern") ?? "";
  return (
    type === "tel" ||
    NUMERIC_HINT.test(input.getAttribute("inputmode") ?? "") ||
    DIGIT_PATTERN.test(pattern)
  );
}

function fieldReason(input) {
  const type = (input.getAttribute("type") ?? "text").toLowerCase();
  const autocomplete = (input.getAttribute("autocomplete") ?? "").toLowerCase();
  const tokens = autocomplete.split(/\s+/u);
  if (type === "password" || tokens.some((t) => PASSWORD_AUTOCOMPLETE.has(t)))
    return "password_input";
  if (tokens.includes(OTP_AUTOCOMPLETE)) return "otp_input";
  if (tokens.some((t) => t.startsWith("cc-"))) return "card_form";
  if (!isTextLike(input)) return null;
  const name = labelText(input);
  const folded = fold(name);
  if (PASSWORD_NAME.test(folded)) return "password_input";
  if (CARD_NAME.test(folded)) return "card_form";
  if (OTP_STRONG.test(folded)) return "otp_input";
  const benign = NOT_A_SECRET.test(folded);
  if (!benign && OTP_CODE.test(folded)) return "otp_input";
  if (
    isCredentialField({
      role: "textbox",
      inputType: type,
      autocomplete,
      name,
    })
  )
    return "password_input";
  // A bare numeric box of four to eight digits is shaped like a code.
  const max = maxLengthOf(input);
  if (
    !benign &&
    max !== null &&
    max >= NUMERIC_BOX_MIN &&
    max <= NUMERIC_BOX_MAX &&
    looksNumeric(input)
  )
    return "otp_input";
  return null;
}

/**
 * Look at one page and say whether the person must take over, and why.
 * Reasons: password_input, otp_input, robot_check, card_form, page_too_large,
 * detection_error. Anything that cannot be read is a hand-over.
 *
 * @param {Document} doc
 * @returns {{handOver: boolean, reason: string|null}}
 */
export function detectReason(doc) {
  try {
    if (doc === null || typeof doc !== "object")
      return verdict("detection_error");
    // Strongest and cheapest first: a real password field is decisive.
    if (
      doc.querySelector(
        'input[type="password" i], input[autocomplete~="current-password" i], input[autocomplete~="new-password" i]',
      )
    )
      return verdict("password_input");
    if (doc.querySelector(CAPTCHA_CONTAINERS)) return verdict("robot_check");

    const frames = doc.querySelectorAll("iframe, frame");
    if (frames.length > MAX_FRAMES) return verdict("page_too_large");
    for (const frame of frames) {
      const kind = frameKind(frame.getAttribute("src") ?? "");
      if (kind) return verdict(kind);
    }

    // Only fields you can type in count toward the budget: a list of 600
    // checkboxes is not a reason to hand over.
    let typable = 0;
    const boxes = new Map();
    const fields = doc.querySelectorAll("input, textarea");
    if (fields.length > MAX_FIELDS) return verdict("page_too_large");
    for (const input of fields) {
      const tag = input.tagName?.toLowerCase();
      if (tag === "textarea") {
        if (isCredentialField({ role: "textbox", name: labelText(input) }))
          return verdict("password_input");
        continue;
      }
      if (!isTextLike(input)) {
        // A password or code autocomplete can sit on any type.
        const reason = fieldReason(input);
        if (reason) return verdict(reason);
        continue;
      }
      typable += 1;
      if (typable > MAX_INPUTS) return verdict("page_too_large");
      const reason = fieldReason(input);
      if (reason) return verdict(reason);
      if (maxLengthOf(input) === 1) {
        const group = input.form ?? doc;
        const count = (boxes.get(group) ?? 0) + 1;
        if (count >= BOX_RUN) return verdict("otp_input");
        boxes.set(group, count);
      }
    }
    return CLEAR;
  } catch {
    return verdict("detection_error");
  }
}

/** True when the person must take over this page. */
export function detect(doc) {
  return detectReason(doc).handOver;
}

function plain(value) {
  let text;
  try {
    text = String(value);
  } catch {
    return "unknown";
  }
  // biome-ignore lint/suspicious/noControlCharactersInRegex: strips control characters on purpose
  return text.replace(/[\u0000-\u001f\u007f]/gu, "").slice(0, MAX_TEXT);
}

/**
 * The gate between the browser channel and the agent.
 *
 * `cdp` needs: send(method, params), onKey(fn) and onFrame(fn), each returning
 * an unsubscribe function. `channel` needs push(item). While handed over every
 * observer is detached (not just filtered), every CDP call from the agent is
 * refused, and DOM reads come back redacted. A key is never passed on with its
 * value: the agent only learns that a person pressed one.
 *
 * `begin` and `handBack` are host-only: nothing here authenticates the caller,
 * so the wiring must expose handBack only to the admin app over an
 * authenticated channel and hand the tool layer `agentApi` and nothing else.
 *
 * Memory: no queue and no timer. State is a few strings and one counter.
 */
export class HandOver {
  #cdp;
  #channel;
  #notify;
  #active = false;
  #host = "";
  #reason = "";
  #epoch = 0;
  #attachment = 0;
  #unsubscribes = [];
  #detachFailures = 0;

  constructor(cdp, { channel, notify } = {}) {
    if (!cdp || typeof cdp.send !== "function")
      throw new TypeError("HandOver needs a CDP channel.");
    if (!channel || typeof channel.push !== "function")
      throw new TypeError("HandOver needs an agent channel.");
    this.#cdp = cdp;
    this.#channel = channel;
    this.#notify = notify;
    this.#attach();

    this.agentApi = Object.freeze({
      send: (method, params) => this.#agentSend(method, params),
      readDom: (reader) => this.#agentReadDom(reader),
      isHandedOver: () => this.#active,
    });
  }

  /** True while the person has the tab. */
  get active() {
    return this.#active;
  }

  /** What an admin screen needs to show. */
  state() {
    return {
      active: this.#active,
      host: this.#host,
      reason: this.#reason,
      detachFailures: this.#detachFailures,
    };
  }

  #attach() {
    if (this.#unsubscribes.length > 0) return;
    const attachment = ++this.#attachment;
    const live = () => !this.#active && attachment === this.#attachment;
    const subscriptions = [
      this.#cdp.onKey?.(() => {
        if (live()) this.#channel.push({ type: "key" });
      }),
      this.#cdp.onFrame?.((frame) => {
        if (live()) this.#channel.push({ type: "frame", data: frame?.data });
      }),
    ];
    this.#unsubscribes = subscriptions.filter((u) => typeof u === "function");
  }

  #detach() {
    // Invalidate every observer first, so one that fails to unsubscribe is
    // still dead when it fires.
    this.#attachment += 1;
    const unsubscribes = this.#unsubscribes;
    this.#unsubscribes = [];
    for (const unsubscribe of unsubscribes) {
      try {
        unsubscribe();
      } catch {
        this.#detachFailures += 1;
      }
    }
  }

  /**
   * The person takes the tab. State flips before anything else happens, so a
   * failure after this point can only leave the tab more closed.
   */
  async begin(host, reason) {
    if (this.#active) return false;
    this.#active = true;
    this.#epoch += 1;
    this.#host = plain(host);
    this.#reason = plain(reason);
    this.#detach();
    await this.#notify?.({
      active: true,
      host: this.#host,
      reason: this.#reason,
    });
    return true;
  }

  /** The admin taps Hand back. Returns false when nobody had the tab. */
  async handBack() {
    if (!this.#active) return false;
    this.#attach();
    this.#active = false;
    this.#host = "";
    this.#reason = "";
    await this.#notify?.({ active: false, host: "", reason: "" });
    return true;
  }

  /**
   * Run a page probe (it returns {handOver, reason}). A probe that throws or
   * answers something else is a hand-over. Returns true while handed over.
   */
  async checkPage(host, probe) {
    let result;
    try {
      result = await probe();
    } catch {
      result = null;
    }
    const valid =
      result !== null &&
      typeof result === "object" &&
      typeof result.handOver === "boolean";
    if (!valid) {
      await this.begin(host, "detection_error");
      return true;
    }
    if (result.handOver) {
      await this.begin(host, result.reason ?? "detection_error");
      return true;
    }
    return this.#active;
  }

  async #agentSend(method, params) {
    if (this.#active) throw new HandOverError();
    const epoch = this.#epoch;
    let result;
    try {
      result = await this.#cdp.send(method, params);
    } catch (error) {
      // An error text may carry page content: say nothing of it once handed over.
      if (this.#active || epoch !== this.#epoch) throw new HandOverError();
      throw error;
    }
    if (this.#active || epoch !== this.#epoch) throw new HandOverError();
    return result;
  }

  async #agentReadDom(reader) {
    if (this.#active) return { redacted: true };
    const epoch = this.#epoch;
    let value;
    try {
      value = await reader();
    } catch (error) {
      // The error text may carry page content: say nothing of it once handed over.
      if (this.#active || epoch !== this.#epoch) return { redacted: true };
      throw error;
    }
    if (this.#active || epoch !== this.#epoch) return { redacted: true };
    return value;
  }
}
