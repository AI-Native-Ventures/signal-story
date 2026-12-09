// The command the deploy workflow runs before it touches Fly. Fails closed: it checks unconditionally (no "am I
// the main module" test, so a symlinked path cannot make it a silent no-op), takes no arguments, and any
// error or unexpected input exits 1 with a reason. Reads GITHUB_REF, FLY_APP and FLY_CONFIG from the
// environment and the config file from disk. No network, no secrets.
import { readFileSync } from "node:fs";
import { CANARY_APP, CANARY_REF, checkCanaryTarget } from "./canary-deploy-guard.mjs";

function refuse(reasons) {
  for (const r of reasons) console.error(`canary deploy refused: ${r}`);
  process.exit(1);
}

try {
  if (process.argv.length > 2) refuse([`unexpected arguments: ${JSON.stringify(process.argv.slice(2))}`]);
  const { GITHUB_REF: ref, FLY_APP: app, FLY_CONFIG: config } = process.env;
  const missing = ["GITHUB_REF", "FLY_APP", "FLY_CONFIG"].filter((k) => !process.env[k]);
  if (missing.length > 0) refuse([`missing environment: ${missing.join(", ")}`]);
  let toml;
  try {
    toml = readFileSync(config, "utf8");
  } catch (e) {
    refuse([`cannot read the Fly config ${JSON.stringify(config)}: ${e.code ?? e.message}`]);
  }
  const problems = checkCanaryTarget({ ref, app, config, toml });
  if (problems.length > 0) refuse(problems);
  console.log(`canary deploy target ok: ${CANARY_APP} from ${CANARY_REF}`);
} catch (e) {
  refuse([`unexpected error: ${e?.message ?? e}`]);
}
