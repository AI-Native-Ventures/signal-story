/**
 * The build channel: `canary` for the team's early builds, anything else (or nothing) for the release a client's admin runs.
 * Set at build time as VITE_SS_CHANNEL. `import.meta.env` is absent when this file runs under plain Node (the unit tests),
 * so it is read defensively and a test can pass a channel in instead.
 */
export function buildChannel(): string | undefined {
  const env = (import.meta as { env?: { VITE_SS_CHANNEL?: string } }).env;
  return env?.VITE_SS_CHANNEL;
}

export function isCanary(
  channel: string | undefined = buildChannel(),
): boolean {
  return channel === "canary";
}
