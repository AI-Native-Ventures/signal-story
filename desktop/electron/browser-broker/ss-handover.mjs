import {
  classifyField,
  collectFields,
  isTypable,
  newCollection,
  newScan,
  PASSWORD_SELECTOR,
  rememberPassword,
} from "./ss-fields.mjs";

/**
 * Hand-over (P6-T30). When a page asks for a password, a one-time code, a robot
 * check or a card, the tab belongs to the person. From that moment no
 * screenshot, no page text and no keystroke may reach the agent until an admin
 * taps Hand back.
 *
 * Two parts:
 *   detect / detectReason  pure page checks over a DOM document. They fail
 *                          closed (ruling R97): the agent may type only into a
 *                          field that ss-fields.mjs can positively classify as
 *                          safe; every other field, and anything unreadable,
 *                          is a hand-over.
 *   HandOver               the gate between the browser channel and the agent.
 *                          The agent only ever holds `agentApi`; begin and
 *                          handBack belong to the host.
 */

const MAX_INPUTS = 500;
const MAX_FRAMES = 200;
// Hard ceiling on all fields read at all (label lookup is the costly part).
const MAX_FIELDS = 2000;
const MAX_TEXT = 100;
const BOX_RUN = 4;

export class HandOverError extends Error {
  constructor() {
    super("hand_over_active");
    this.name = "HandOverError";
    this.code = "hand_over_active";
  }
}

const CAPTCHA_CONTAINERS = ".g-recaptcha, .h-captcha, .cf-turnstile";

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

/**
 * Every field on the page with the verdict for it, for tests and measuring.
 * A field is safe only when ss-fields.mjs positively classifies it. Open
 * shadow roots are walked; frames are not.
 *
 * @param {Document} doc
 * @returns {{element: Element, safe: boolean, reason: string|null, via: string|null}[]}
 */
export function fieldReport(doc) {
  const acc = newCollection();
  collectFields(doc, acc);
  const ctx = newScan();
  return acc.fields.map((element) => ({
    element,
    ...classifyField(element, ctx),
  }));
}

const MAX_FRAME_DEPTH = 3;
const FRAME_NEEDS_READING = /^(?:about:|javascript:|data:|blob:)/iu;

/**
 * A URL attribute as the URL parser reads it: tabs and newlines removed
 * everywhere, leading and trailing control characters and spaces trimmed. So
 * "java\nscript:" is "javascript:".
 */
function cleanUrl(text) {
  let out = "";
  for (const ch of text) {
    const code = ch.codePointAt(0);
    if (code !== 9 && code !== 10 && code !== 13) out += ch;
  }
  let start = 0;
  let end = out.length;
  while (start < end && out.charCodeAt(start) <= 0x20) start += 1;
  while (end > start && out.charCodeAt(end - 1) <= 0x20) end -= 1;
  return out.slice(start, end);
}

const isEmbed = (frame) => {
  const tag = String(frame.tagName ?? "").toLowerCase();
  return tag === "object" || tag === "embed";
};

/** The address a frame, object or embed loads, cleaned. */
function frameSource(frame) {
  const name =
    String(frame.tagName ?? "").toLowerCase() === "object" ? "data" : "src";
  return cleanUrl(frame.getAttribute(name) ?? "");
}

/** True when the address is on the page's own origin, or cannot be told apart. */
function sameOriginOrUnknown(src, frame, origin) {
  try {
    const base = frame.baseURI || frame.ownerDocument?.baseURI || undefined;
    const url = new URL(src, base);
    if (url.protocol !== "https:" && url.protocol !== "http:") return true;
    if (!origin || origin === "null") return true;
    return url.origin === origin;
  } catch {
    return true;
  }
}

/**
 * A frame whose page the broker must read itself, or hand over: everything
 * that is not plainly another origin. Objects and embeds with no address hold
 * nothing to read.
 */
function mustReadFrame(frame, origin) {
  if (frame.hasAttribute("srcdoc")) return true;
  const src = frameSource(frame);
  if (src === "") return !isEmbed(frame);
  if (FRAME_NEEDS_READING.test(src)) return true;
  return sameOriginOrUnknown(src, frame, origin);
}

/** The document inside a frame, or null when it is cross-origin or closed. */
function frameDocument(frame) {
  try {
    return frame.contentDocument ?? null;
  } catch {
    return null;
  }
}

const MAX_SRCDOC = 200000;

/** The markup of a srcdoc frame as a document of its own, or null. */
function parseSrcdoc(frame, fallback) {
  try {
    const text = frame.getAttribute("srcdoc") ?? "";
    if (text.length > MAX_SRCDOC) return null;
    const Parser = frame.ownerDocument?.defaultView?.DOMParser ?? fallback;
    if (typeof Parser !== "function") return null;
    return new Parser().parseFromString(text, "text/html");
  } catch {
    return null;
  }
}

/**
 * Scan one document (and the frames it holds that can be read) into `acc`.
 * Returns a verdict when the page already says "hand over", else null.
 */
function scanDocument(doc, acc, depth) {
  // A page in designMode is one big text box.
  if (doc.designMode === "on") return verdict("unclassified_field");
  // Strongest and cheapest first: a real password field is decisive. Every
  // one is remembered, so it stays secret if a toggle turns it into text.
  const passwords = doc.querySelectorAll(PASSWORD_SELECTOR);
  if (passwords.length > 0) {
    let seen = 0;
    for (const field of passwords) {
      if (seen++ >= MAX_FIELDS) break;
      rememberPassword(field);
    }
    return verdict("password_input");
  }
  if (doc.querySelector(CAPTCHA_CONTAINERS)) return verdict("robot_check");

  acc.parser ??= doc.defaultView?.DOMParser;
  acc.origin ??= doc.defaultView?.location?.origin ?? null;
  const before = acc.frames.length;
  collectFields(doc, acc);
  if (acc.tooLarge) return verdict("page_too_large");
  if (acc.unreadable) return verdict(acc.unreadable);
  const frames = acc.frames.slice(before);
  if (acc.frames.length > MAX_FRAMES) return verdict("page_too_large");
  for (const frame of frames) {
    const kind = frameKind(frameSource(frame));
    if (kind) return verdict(kind);
  }
  for (const frame of frames) {
    if (!mustReadFrame(frame, acc.origin)) continue;
    if (depth >= MAX_FRAME_DEPTH) return verdict("unreadable_frame");
    // The page the frame holds now, and the markup it was given: both are read.
    const inner = frameDocument(frame);
    const given = frame.hasAttribute("srcdoc")
      ? parseSrcdoc(frame, acc.parser)
      : null;
    if (inner === null && given === null) return verdict("unreadable_frame");
    if (frame.hasAttribute("srcdoc") && given === null)
      return verdict("unreadable_frame");
    for (const part of [inner, given]) {
      if (part === null) continue;
      const found = scanDocument(part, acc, depth + 1);
      if (found) return found;
    }
  }
  return null;
}

/**
 * Look at one page and say whether the person must take over, and why.
 * Reasons: password_input, otp_input, card_form, robot_check (the page says
 * so), unclassified_field (a field or widget nobody can positively call
 * safe), read_limit, page_too_large, shadow_unreadable and unreadable_frame
 * (something that may hold a field cannot be read), detection_error. Anything
 * that cannot be read is a hand-over.
 *
 * @param {Document} doc
 * @returns {{handOver: boolean, reason: string|null}}
 */
export function detectReason(doc) {
  try {
    if (doc === null || typeof doc !== "object")
      return verdict("detection_error");
    const acc = newCollection();
    const early = scanDocument(doc, acc, 0);
    if (early) return early;

    // Budget first: only fields you can type in count, so a list of 600
    // checkboxes is not a reason to hand over. Digit boxes (one character
    // each) are counted per page, not per form, so splitting them across
    // forms hides nothing.
    let typable = 0;
    let boxes = 0;
    for (const field of acc.fields) {
      if (!isTypable(field)) continue;
      typable += 1;
      if (typable > MAX_INPUTS) return verdict("page_too_large");
      const max = Number.parseInt(field.getAttribute("maxlength") ?? "", 10);
      const size = Number.parseInt(field.getAttribute("size") ?? "", 10);
      if (max === 1 || (Number.isNaN(max) && size === 1)) boxes += 1;
    }
    if (boxes >= BOX_RUN) return verdict("otp_input");

    // The gate: every field must be positively safe.
    const ctx = newScan();
    for (const field of acc.fields) {
      const got = classifyField(field, ctx);
      if (!got.safe) return verdict(got.reason);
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
