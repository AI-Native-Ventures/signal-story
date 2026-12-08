const MAX_COPIED_RELAY_ERROR_CHARS = 512;

/**
 * Include relay HTTP error text in campaign-start copy details. Other thrown
 * text can contain local paths or credentials, so keep the broader diagnostic
 * policy unchanged.
 */
export function discoveryStartRelayErrorDetails(error: unknown): string | null {
  const message =
    error instanceof Error
      ? error.message.trim()
      : typeof error === "string"
        ? error.trim()
        : "";
  if (!/^relay returned \d{3}: /u.test(message)) return null;

  const singleLine = message.replace(/[\r\n\t]+/gu, " ").replace(/ +/gu, " ");
  const truncated = singleLine.length > MAX_COPIED_RELAY_ERROR_CHARS;
  const bounded = singleLine.slice(0, MAX_COPIED_RELAY_ERROR_CHARS);
  return `error=${JSON.stringify(`${bounded}${truncated ? "..." : ""}`)}`;
}
