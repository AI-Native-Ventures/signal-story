// Signal Story sign-in plumbing for the Electron main process: the link the mail points at, and where the API lives.
//
// The mail's page opens `signalstory://auth?t=<token>`. The OS hands that URL to the app, and it goes straight to the
// renderer (the sign-in screen spends the token with the relay). It never goes to the native host and is never logged.

const AUTH_SCHEME = "signalstory";
const AUTH_HOST = "auth";
// 32 random bytes as base64url without padding, as the relay mints them (crates/buzz-relay/src/ss/auth_link.rs).
const TOKEN_SHAPE = /^[A-Za-z0-9_-]{43}$/;

/** True for any `signalstory://` URL, whatever its host. */
export function isSignalStoryUrl(value) {
  return (
    typeof value === "string" && /^signalstory:\/\//i.test(value.slice(0, 16))
  );
}

/**
 * True for a `signalstory://` URL that is meant for the sign-in screen: its authority names `auth` (the host, or a
 * host smuggled behind credentials or a port). Every other `signalstory://` link (invite, connect, message) belongs to
 * the native host. A link caught here that is not a well-formed sign-in link is dropped, never forwarded, because its
 * query may be the one-time token.
 */
export function isAuthUrl(value) {
  if (!isSignalStoryUrl(value)) return false;
  const authority = value.slice("signalstory://".length).split(/[/?#]/, 1)[0];
  return /auth/i.test(authority);
}

/**
 * The token in `signalstory://auth?t=<token>`, or null for anything else: another host, a path, a fragment, a second
 * parameter, a repeated `t`, credentials, or a value that is not token-shaped.
 */
export function parseAuthLink(value) {
  if (!isSignalStoryUrl(value) || value.length > 256) return null;
  let url;
  try {
    url = new URL(value);
  } catch {
    return null;
  }
  if (
    url.protocol.slice(0, -1).toLowerCase() !== AUTH_SCHEME ||
    url.hostname.toLowerCase() !== AUTH_HOST ||
    (url.pathname !== "" && url.pathname !== "/") ||
    url.hash !== "" ||
    url.username !== "" ||
    url.password !== "" ||
    url.port !== ""
  ) {
    return null;
  }
  const keys = [...url.searchParams.keys()];
  const tokens = url.searchParams.getAll("t");
  if (keys.length !== 1 || tokens.length !== 1) return null;
  return TOKEN_SHAPE.test(tokens[0]) ? tokens[0] : null;
}

/**
 * Holds the newest link until the renderer takes it. A link can arrive before the sign-in screen has mounted (the app
 * was started by the link), so the renderer asks for it when it starts and is told when a new one arrives.
 * A newer link replaces an older one: only the last mail is any use.
 */
export function createAuthLinkInbox({ notify = () => {} } = {}) {
  let pending = null;
  return {
    push(token) {
      if (typeof token !== "string" || !TOKEN_SHAPE.test(token)) return false;
      pending = token;
      notify();
      return true;
    },
    take() {
      const token = pending;
      pending = null;
      return token;
    },
    hasPending: () => pending !== null,
  };
}

function isLoopback(hostname) {
  const host = hostname.replace(/^\[|\]$/g, "").toLowerCase();
  return host === "localhost" || host === "127.0.0.1" || host === "::1";
}

/**
 * `SS_API_BASE`: where the app talks to the relay when it is not the one the build names (the fixture server in the
 * screen checks, a local relay in the end to end checks). Only an https origin, or http to this computer, and nothing
 * but an origin. Anything else is ignored, so a stray variable cannot point the app at plain http somewhere else.
 * A packaged (installed) app takes loopback origins only: a variable in the environment of an installed canary or
 * release app must never send the person's email, sign-in token and signed requests to another host.
 */
export function apiBaseFromEnv(env, { packaged = false } = {}) {
  const raw =
    typeof env?.SS_API_BASE === "string" ? env.SS_API_BASE.trim() : "";
  if (raw === "") return null;
  let url;
  try {
    url = new URL(raw);
  } catch {
    return null;
  }
  if (url.username || url.password || url.search || url.hash) return null;
  if (url.pathname !== "/" && url.pathname !== "") return null;
  if (
    url.protocol !== "https:" &&
    !(url.protocol === "http:" && isLoopback(url.hostname))
  ) {
    return null;
  }
  if (packaged && !isLoopback(url.hostname)) return null;
  return url.origin;
}
