// Refuses to let the canary deploy workflow aim at anything but the Signal Story canary app, from develop.
// The workflow runs this before it touches Fly. Pure check function plus a small CLI (reads GITHUB_REF, FLY_APP,
// FLY_CONFIG from the environment, and the config file from disk). No network, no secrets.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export const CANARY_APP = "signal-story-relay-canary";
export const CANARY_CONFIG = "deploy/fly/signal-story-relay-canary.toml";
export const CANARY_REF = "refs/heads/develop";

/** Returns a list of problems. An empty list means the target is the canary and nothing else. */
export function checkCanaryTarget({ ref, app, config, toml }) {
  const problems = [];
  if (ref !== CANARY_REF) problems.push(`ref must be ${CANARY_REF}, got ${JSON.stringify(ref ?? null)}`);
  if (app !== CANARY_APP) problems.push(`app must be ${CANARY_APP}, got ${JSON.stringify(app ?? null)}`);
  if (config !== CANARY_CONFIG) problems.push(`config must be ${CANARY_CONFIG}, got ${JSON.stringify(config ?? null)}`);
  const text = typeof toml === "string" ? toml : "";
  if (!new RegExp(`^app = "${CANARY_APP}"$`, "m").test(text)) problems.push(`Fly config must name app ${CANARY_APP}`);
  if (!/^SS_ENV = "canary"$/m.test(text)) problems.push('Fly config must set SS_ENV = "canary"');
  if (/prod/i.test(text)) problems.push("Fly config must not mention prod or production");
  return problems;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const config = process.env.FLY_CONFIG;
  let toml;
  try {
    toml = readFileSync(config ?? "", "utf8");
  } catch {
    toml = undefined;
  }
  const problems = checkCanaryTarget({ ref: process.env.GITHUB_REF, app: process.env.FLY_APP, config, toml });
  if (problems.length > 0) {
    for (const p of problems) console.error(`canary deploy refused: ${p}`);
    process.exit(1);
  }
  console.log(`canary deploy target ok: ${CANARY_APP} from ${CANARY_REF}`);
}
