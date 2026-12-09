// Refuses to let the canary deploy workflow aim at anything but the Signal Story canary app, from develop.
// Pure check function (no I/O, no network, no secrets). The command line that the workflow runs is
// canary-deploy-guard-cli.mjs, which calls this and fails closed.

export const CANARY_APP = "signal-story-relay-canary";
export const CANARY_CONFIG = "deploy/fly/signal-story-relay-canary.toml";
export const CANARY_REF = "refs/heads/develop";

/** Value of a top-level or [env] `KEY = "value"` line (a line that starts with the key), or undefined. */
function tomlValue(text, key) {
  const m = new RegExp(`^${key} = "([^"\\n]*)"$`, "m").exec(text);
  return m ? m[1] : undefined;
}

/** Returns a list of problems. An empty list means the target is the canary and nothing else. */
export function checkCanaryTarget({ ref, app, config, toml }) {
  const problems = [];
  if (ref !== CANARY_REF) problems.push(`ref must be ${CANARY_REF}, got ${JSON.stringify(ref ?? null)}`);
  if (app !== CANARY_APP) problems.push(`app must be ${CANARY_APP}, got ${JSON.stringify(app ?? null)}`);
  if (config !== CANARY_CONFIG) problems.push(`config must be ${CANARY_CONFIG}, got ${JSON.stringify(config ?? null)}`);
  const text = typeof toml === "string" ? toml : "";
  if (text === "") problems.push("Fly config is missing or empty");
  if (tomlValue(text, "app") !== CANARY_APP) problems.push(`Fly config must name app ${CANARY_APP}`);
  if (tomlValue(text, "SS_ENV") !== "canary") problems.push('Fly config must set SS_ENV = "canary"');
  if (/prod/i.test(text)) problems.push("Fly config must not mention prod or production");
  // The canary is never open: these two default to false when unset, and only "true" or "1" count as on.
  for (const key of ["BUZZ_REQUIRE_AUTH_TOKEN", "BUZZ_REQUIRE_RELAY_MEMBERSHIP"]) {
    const v = tomlValue(text, key);
    if (v !== "true" && v !== "1") problems.push(`Fly config must set ${key} to "true" (got ${JSON.stringify(v ?? null)})`);
  }
  // The app role cannot change the schema, so the running relay never migrates. Migrations are the release
  // command, run as the owner role.
  if (/^\s*BUZZ_AUTO_MIGRATE\s*=/m.test(text)) problems.push("Fly config must not set BUZZ_AUTO_MIGRATE (the app role cannot migrate)");
  const release = tomlValue(text, "release_command") ?? /^release_command = "(.*)"$/m.exec(text)?.[1];
  if (release === undefined) {
    problems.push("Fly config must have a release_command that runs the migrations as the owner role");
  } else if (!release.includes("buzz-admin migrate") || !release.includes("SS_MIGRATION_DATABASE_URL")) {
    problems.push("release_command must run `buzz-admin migrate` with SS_MIGRATION_DATABASE_URL");
  }
  return problems;
}
