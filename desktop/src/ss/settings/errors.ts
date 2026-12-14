import { SsApiError } from "../api/client.ts";

/** The relay's machine code for a failure, or "" for anything else (a bug, an abort). */
export function codeOf(error: unknown): string {
  return error instanceof SsApiError ? error.code : "";
}

/** This computer was signed out (another device pressed Sign out everywhere, or it was signed out here). */
export function isSignedOut(error: unknown): boolean {
  return (
    error instanceof SsApiError &&
    error.status === 401 &&
    (error.code === "not_signed_in" || error.code === "device_signed_out")
  );
}

/** The role does not allow it (403). */
export function isForbidden(error: unknown): boolean {
  return error instanceof SsApiError && error.status === 403;
}
