// The entrepreneur portal's one way to talk to the relay: packages/portal-core's portalApi (same-origin fetch with the
// session cookie, ApiError) under the base path /api/ss/team. There is no second fetch layer here.
//
//   teamApi.get("/me")  ->  GET /api/ss/team/me
//
// A failure is portal-core's ApiError { status, code }: `code` is the server's {"error": "..."} word (not_allowed,
// wrong_code, not_yet, ...), never text to show; a screen maps it to its own t(key).
//
// Two answers are the app's business, not the screen's:
//   - 401 on any call except /auth/*: the session ended (signed out, expired, signed out on another phone). The handler
//     set with setSignedOutHandler runs (it clears the session and goes to /sign-in) and the error is thrown on.
//     /auth/* is the sign-in itself: its 401 wrong_code is the screen's error state, not a signed-out person.
//   - 403 (not_allowed, not_yet, bad_origin): thrown as an ApiError and nothing else. The person stays where they are and
//     the screen shows its error state.
import { ApiError, portalApi } from "@signal-story/portal-core";

export { ApiError };

/** Every entrepreneur call starts here (the relay's team routes, same host as the portal). */
export const TEAM_BASE = "/api/ss/team";

type SignedOutHandler = () => void;
let signedOut: SignedOutHandler = () => {};

/** What to do when a call answers 401: the app sets it once at start (main.tsx). Returns the one it replaced. */
export function setSignedOutHandler(handler: SignedOutHandler): SignedOutHandler {
  const previous = signedOut;
  signedOut = handler;
  return previous;
}

export type CallOptions = {
  /**
   * Default true: a 401 runs the signed-out handler. Pass false for the one call that asks "am I signed in?" (GET /me at
   * start): its 401 is an answer, and the router decides where a signed-out person goes.
   */
  handle401?: boolean;
};

async function guarded<T>(path: string, options: CallOptions | undefined, run: () => Promise<T>): Promise<T> {
  try {
    return await run();
  } catch (error) {
    const isSignIn = path.startsWith("/auth/");
    if (error instanceof ApiError && error.status === 401 && !isSignIn && options?.handle401 !== false) signedOut();
    throw error;
  }
}

const url = (path: string) => `${TEAM_BASE}${path}`;

export const teamApi = {
  get: <T = unknown>(path: string, options?: CallOptions) =>
    guarded(path, options, () => portalApi.get<T>(url(path))),
  post: <T = unknown>(path: string, body?: unknown, options?: CallOptions) =>
    guarded(path, options, () => portalApi.post<T>(url(path), body)),
  put: <T = unknown>(path: string, body?: unknown, options?: CallOptions) =>
    guarded(path, options, () => portalApi.put<T>(url(path), body)),
  patch: <T = unknown>(path: string, body?: unknown, options?: CallOptions) =>
    guarded(path, options, () => portalApi.patch<T>(url(path), body)),
};
