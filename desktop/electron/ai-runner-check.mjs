// The AI account check that runs on the Mac (P1-T18).
//
// The agents think through Claude Code or Codex, signed in on the agents' home computer. This module asks the runner a
// one word question and reports whether it answered. The app sends the result to the relay in its next heartbeat
// (`ai` in the heartbeat body, desktop/src/ss/computer/types.ts `AiStatus`); the relay decides what it means
// (crates/buzz-relay/src/ss/connections/ai_account.rs).
//
// What this module never does:
// - It never reads the keychain. When the Codex test fails, its sign-in is read with `readCodexAccount`
//   (ai-subscriptions.mjs), which forces Codex's file credential store and so cannot reach the keychain: no account there
//   is reported as `not_signed_in`. A passing test is `ok` whatever that read finds, so a Codex that keeps its login in
//   the keychain and works is not misreported. Claude Code's credential lives in the keychain on a Mac (the prompt is in
//   claude-credential-access.mjs, behind an explicit button, and automatic scanning stays away from it), so Claude
//   Code's sign-in cannot be read here. LIMIT: a signed-out Claude Code is reported as `test_failed`, never as
//   `not_signed_in`, and `signedIn` for Claude Code only means "answered".
// - It never keeps or logs what the runner said. The result carries a verdict word and nothing else.
// - It never hands the runner the app's environment: the runner gets PATH, the home folder variable and, on Windows, the
//   few system variables a Windows process needs to start and reach the network. No key or token variable is passed.
import { spawn } from "node:child_process";
import { access } from "node:fs/promises";
import { constants } from "node:fs";
import os from "node:os";
import path from "node:path";
import { findCodex, readCodexAccount } from "./ai-subscriptions.mjs";

/** The question both runners are asked. */
export const TEST_PROMPT = "Reply with the single word OK.";
/** How long a check may take before it is called a timeout. */
export const DEFAULT_TIMEOUT_MS = 60_000;
/** A result younger than this is reused when Connections opens. */
export const STALE_AFTER_MS = 10 * 60_000;
/** How often the app checks on its own. */
export const CHECK_EVERY_MS = 30 * 60_000;
/** The runners an agent can use, and the one used when nothing says otherwise. */
export const RUNNERS = ["claude_code", "codex"];
export const DEFAULT_RUNNER = "claude_code";

/** A reply is a few words. Anything longer than this is not an answer to the test, and is not kept. */
const MAX_OUTPUT_BYTES = 64 * 1024;
/** The longest the Codex sign-in read may take (it is also cut to the check's own timeout). */
const SIGN_IN_READ_MS = 15_000;
/** Longest wait for the Windows process tree to close after a timeout. */
const KILL_WAIT_MS = 3000;

const isRunner = (value) => RUNNERS.includes(value);

/**
 * True when the reply says OK as a word. Matching the two letters inside other words would pass "OAuth token has
 * expired" (token) and "the session is broken", so the letters must stand alone: the start or end of the reply, or
 * next to anything that is not a letter or a digit. The reply is trimmed and read in any case.
 */
function saysOk(output) {
  return /(^|[^A-Z0-9])OK($|[^A-Z0-9])/.test(output.trim().toUpperCase());
}

/**
 * `signedIn` is true when the runner answered, or when Codex's file login was found even though its test failed (a rate
 * limit, say). It is false for `not_signed_in` and for anything the app cannot tell. Claude Code's login is in the
 * keychain, which is never read, so for Claude Code it only means "answered".
 */
const verdict = (runner, detail, now, loginFound = false) => ({
  runner,
  signedIn: detail === "ok" || loginFound,
  testOk: detail === "ok",
  checkedAt: new Date(now()).toISOString(),
  detail,
});

async function executable(file) {
  try {
    await access(file, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

/** Locate Claude Code without assuming a packaged app inherits a login shell PATH. */
export async function findClaude({
  home = os.homedir(),
  env = process.env,
  platform = process.platform,
} = {}) {
  const name = platform === "win32" ? "claude.exe" : "claude";
  const dirs = [
    path.join(home, ".local", "bin"),
    path.join(home, ".claude", "local"),
    ...(env.PATH ?? env.Path ?? "").split(path.delimiter),
    ...(platform === "darwin" ? ["/opt/homebrew/bin", "/usr/local/bin"] : []),
    ...[
      ".bun/bin",
      ".volta/bin",
      ".npm-global/bin",
      ".local/share/pnpm",
      ".asdf/shims",
      ".local/share/mise/shims",
    ].map((rel) => path.join(home, ...rel.split("/"))),
  ];
  if (platform === "win32" && env.APPDATA)
    dirs.push(path.join(env.APPDATA, "npm"));
  for (const dir of dirs.filter((dir) => dir && path.isAbsolute(dir))) {
    const file = path.join(dir, name);
    if (await executable(file)) return file;
  }
  return null;
}

/**
 * Windows variables copied from the app's environment when present. A Windows process without `SystemRoot` usually
 * cannot start the network stack, so Claude Code and Codex would always fail the check. None of these is a secret.
 */
const WINDOWS_SYSTEM_VARIABLES = [
  "SystemRoot",
  "windir",
  "TEMP",
  "TMP",
  "APPDATA",
  "LOCALAPPDATA",
];

/** A variable by name, ignoring case (Windows variable names are not case sensitive). */
function variable(env, name) {
  const key = Object.keys(env).find(
    (candidate) => candidate.toLowerCase() === name.toLowerCase(),
  );
  return key === undefined ? undefined : env[key];
}

/** The only variables the runner sees: PATH, the home folder variable the platform uses, and on Windows the system ones. */
function runnerEnv({ binary, env, home, platform }) {
  const dirs = [
    path.isAbsolute(binary) ? path.dirname(binary) : null,
    ...(variable(env, "PATH") ?? "").split(path.delimiter),
    ...(platform === "darwin" ? ["/opt/homebrew/bin", "/usr/local/bin"] : []),
    ...(platform !== "win32" ? ["/usr/bin", "/bin"] : []),
  ].filter(Boolean);
  const PATH = [...new Set(dirs)].join(path.delimiter);
  if (platform !== "win32") return { PATH, HOME: env.HOME || home };
  const out = { PATH, USERPROFILE: variable(env, "USERPROFILE") || home };
  for (const name of WINDOWS_SYSTEM_VARIABLES) {
    const value = variable(env, name);
    if (value) out[name] = value;
  }
  return out;
}

function argumentsFor(runner) {
  return runner === "codex"
    ? // Codex refuses to run outside a repository unless told to. The check runs in a plain temporary folder.
      ["exec", "--skip-git-repo-check", TEST_PROMPT]
    : ["-p", TEST_PROMPT, "--output-format", "text"];
}

/** Stop the runner and everything it started. Best effort: the answer to the caller is already decided. */
async function stopTree(child, platform) {
  if (!child.pid) return;
  if (platform !== "win32") {
    try {
      process.kill(-child.pid, "SIGKILL");
    } catch {
      child.kill("SIGKILL");
    }
    return;
  }
  await new Promise((resolve) => {
    const killer = spawn("taskkill", ["/PID", String(child.pid), "/T", "/F"], {
      stdio: "ignore",
      windowsHide: true,
    });
    const timer = setTimeout(() => {
      killer.kill();
      resolve();
    }, KILL_WAIT_MS);
    const done = () => {
      clearTimeout(timer);
      resolve();
    };
    killer.once("error", () => {
      child.kill();
      done();
    });
    killer.once("exit", done);
  });
}

/**
 * Ask the runner to reply "OK" and say whether it did.
 *
 * Resolves with `{ runner, signedIn, testOk, checkedAt, detail }`, where `detail` is one of `ok`, `not_installed`,
 * `not_signed_in` (Codex only), `test_failed` or `timeout`. For Codex, when the test fails the sign-in is read, without
 * the keychain, and no account turns `test_failed` into `not_signed_in`. For Claude Code a signed-out runner can only be told by its words, and
 * any reply that is not OK is `test_failed` (see the limit in the module header). The whole check, sign-in read
 * included, stays within `timeoutMs`. It never rejects for a runner problem; a runner name the app does not know is a
 * programming error and does reject.
 *
 * `bin` and `binArgs` replace the runner program (tests put a fake first); `find`, `readAccount`, `spawnProcess`, `env`,
 * `home` and `platform` are seams for the same reason.
 */
export async function checkRunner({
  runner,
  timeoutMs = DEFAULT_TIMEOUT_MS,
  bin,
  binArgs = [],
  find,
  readAccount = readCodexAccount,
  spawnProcess = spawn,
  env = process.env,
  home = os.homedir(),
  platform = process.platform,
  now = Date.now,
} = {}) {
  if (!isRunner(runner)) throw new Error("The runner is claude_code or codex.");
  let loginFound = false;
  const done = (detail) => verdict(runner, detail, now, loginFound);
  const startedAt = Date.now();

  const binary =
    bin ??
    (await (find ?? (runner === "codex" ? findCodex : findClaude))({
      home,
      env,
      platform,
    }));
  if (!binary) return done("not_installed");
  const childEnv = runnerEnv({ binary, env, home, platform });

  /** Start the runner and say how the test went (a detail word), within `limitMs`. */
  const runTest = (limitMs) =>
    new Promise((resolve) => {
      let settled = false;
      let bytes = 0;
      const chunks = [];
      let timer;
      let child;
      const finish = (detail, { kill = false } = {}) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        if (kill && child) void stopTree(child, platform).catch(() => {});
        resolve(detail);
      };
      try {
        child = spawnProcess(binary, [...binArgs, ...argumentsFor(runner)], {
          env: childEnv,
          cwd: os.tmpdir(),
          stdio: ["ignore", "pipe", "ignore"],
          windowsHide: true,
          // Its own process group on macOS, so a timeout can stop whatever the runner started.
          detached: platform !== "win32",
        });
      } catch {
        return finish("test_failed");
      }
      timer = setTimeout(() => finish("timeout", { kill: true }), limitMs);
      child.once("error", (error) =>
        finish(
          error?.code === "ENOENT" || error?.code === "ENOTDIR"
            ? "not_installed"
            : "test_failed",
        ),
      );
      child.stdout.on("data", (chunk) => {
        bytes += chunk.length;
        if (bytes > MAX_OUTPUT_BYTES)
          return finish("test_failed", { kill: true });
        chunks.push(chunk);
      });
      child.once("close", (code) => {
        if (settled) return;
        const output = Buffer.concat(chunks).toString("utf8");
        finish(code === 0 && saysOk(output) ? "ok" : "test_failed");
      });
    });

  let detail = await runTest(timeoutMs);
  if (runner === "codex" && detail === "test_failed") {
    // The test failed. Was Codex signed in? Read it with Codex's own file store (no keychain). A passing test never
    // gets here, so a Codex that keeps its login in the keychain and works reads `ok`. A read that fails (old Codex,
    // closed early) tells nothing, and the failed test stands.
    const remainingMs = timeoutMs - (Date.now() - startedAt);
    if (remainingMs > 0) {
      try {
        const read = await readAccount(binary, {
          env: childEnv,
          deadlineMs: Math.min(SIGN_IN_READ_MS, remainingMs),
        });
        if (read && !read.account) detail = "not_signed_in";
        else if (read?.account) loginFound = true;
      } catch {
        /* the failed test stands */
      }
    }
  }
  return done(detail);
}

/**
 * Decides when the check runs, and keeps the newest result for the heartbeat.
 *
 * - `refresh()`: run now (first run step 4). Askers who arrive while a check runs share it.
 * - `ensureFresh()`: run only when the last result is older than 10 minutes, or was for another runner (Connections
 *   opens).
 * - `start()` / `stop()`: check now, then every 30 minutes.
 * - `latest()`: the newest result, or `null` before the first one. `checkAi()` is the same for the heartbeat
 *   (`NativeHost.checkAi`): it never waits for a check, because the heartbeat must not miss a beat for a slow runner.
 *   It rejects until there is a result, and the heartbeat then sends no `ai` for that beat.
 *
 * A check that throws keeps the last good result. The runner comes from `getRunner()` each time, because the runner is
 * a per-agent setting that can change.
 */
export function createAiRunnerService({
  getRunner = () => DEFAULT_RUNNER,
  check = checkRunner,
  now = Date.now,
  timeoutMs = DEFAULT_TIMEOUT_MS,
  staleAfterMs = STALE_AFTER_MS,
  everyMs = CHECK_EVERY_MS,
  timers = {
    setInterval: (fn, ms) => globalThis.setInterval(fn, ms),
    clearInterval: (handle) => globalThis.clearInterval(handle),
  },
} = {}) {
  let last = null;
  let lastAt = 0;
  let lastRunner = null;
  let inFlight = null;
  let handle = null;

  const currentRunner = () => {
    try {
      const runner = getRunner();
      return isRunner(runner) ? runner : DEFAULT_RUNNER;
    } catch {
      return DEFAULT_RUNNER;
    }
  };

  function refresh() {
    inFlight ??= (async () => {
      const runner = currentRunner();
      try {
        const result = await check({ runner, timeoutMs });
        last = result;
        lastRunner = runner;
        lastAt = now();
        return result;
      } finally {
        inFlight = null;
      }
    })();
    return inFlight;
  }

  function ensureFresh() {
    if (
      last &&
      lastRunner === currentRunner() &&
      now() - lastAt <= staleAfterMs
    )
      return Promise.resolve(last);
    return refresh();
  }

  return {
    refresh,
    ensureFresh,
    latest: () => last,
    async checkAi() {
      if (!last) throw new Error("The AI check has not run yet.");
      return last;
    },
    start() {
      if (handle !== null) return;
      // A failed check is not worth a crash: the last good result stays, and the next turn tries again.
      void ensureFresh().catch(() => {});
      handle = timers.setInterval(
        () => void refresh().catch(() => {}),
        everyMs,
      );
    },
    stop() {
      if (handle === null) return;
      timers.clearInterval(handle);
      handle = null;
    },
  };
}
