// The portals' one way to talk to the relay: same-origin JSON over fetch.
//
//   portalApi.get(path) / .post(path, body?) / .put(path, body?) / .patch(path, body?)
//
// - Every call is a same-origin fetch with credentials "same-origin" (the session cookie), and the path is used as given.
// - After setPreviewToken(t), every call also sends the header X-Preview-Token (the owner's preview link, before sign-in).
//   setPreviewToken(null) stops sending it.
// - A failure is an ApiError { status, code }. `code` is the server's {"error": "..."} when there is one (a 401 with
//   {"error":"signed_out"} is code "signed_out"), else `http_<status>`; a network failure is status 0, code "network", and a 2xx
//   whose body is not JSON is the response's status with code "bad_response".

/** A failed portal call. `code` is a short machine word to branch on, never text to show. */
export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  constructor(status: number, code: string) {
    super(`${status} ${code}`);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
  }
}

let previewToken: string | null = null;

/** Send X-Preview-Token with every call from now on. Pass null to stop. */
export function setPreviewToken(token: string | null): void {
  previewToken = token;
}

async function errorCode(response: Response): Promise<string> {
  try {
    const body: unknown = await response.json();
    if (body !== null && typeof body === "object" && "error" in body && typeof body.error === "string" && body.error !== "") {
      return body.error;
    }
  } catch {
    // Not JSON (a proxy's page, an empty body): fall through to the status.
  }
  return `http_${response.status}`;
}

async function call<T>(method: "GET" | "POST" | "PUT" | "PATCH", path: string, body?: unknown): Promise<T> {
  const headers = new Headers({ Accept: "application/json" });
  if (previewToken !== null) headers.set("X-Preview-Token", previewToken);
  if (body !== undefined) headers.set("Content-Type", "application/json");
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      credentials: "same-origin",
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError(0, "network");
  }
  if (!response.ok) throw new ApiError(response.status, await errorCode(response));
  const text = await response.text();
  if (text === "") return undefined as T;
  try {
    return JSON.parse(text) as T;
  } catch {
    // A 2xx that is not JSON (a proxy's page): a caller that branches on code still gets an ApiError.
    throw new ApiError(response.status, "bad_response");
  }
}

export const portalApi = {
  get: <T = unknown>(path: string) => call<T>("GET", path),
  post: <T = unknown>(path: string, body?: unknown) => call<T>("POST", path, body),
  put: <T = unknown>(path: string, body?: unknown) => call<T>("PUT", path, body),
  patch: <T = unknown>(path: string, body?: unknown) => call<T>("PATCH", path, body),
};
