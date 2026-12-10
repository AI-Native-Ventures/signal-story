import assert from "node:assert/strict";
import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { after, test } from "node:test";
import {
  checkRunner,
  createAiRunnerService,
  TEST_PROMPT,
} from "./ai-runner-check.mjs";

// Every fake runner is a throwaway program in a temp folder. Nothing here starts a real Claude Code or Codex, calls a
// real account or touches the keychain.
const scratch = await mkdtemp(path.join(os.tmpdir(), "ss-ai-runner-"));
after(() => rm(scratch, { recursive: true, force: true }));

const windows = process.platform === "win32";
const posixOnly = {
  skip: windows ? "the fake runners are shell scripts" : false,
};
let counter = 0;
const next = (name) => path.join(scratch, `${name}-${++counter}`);

/** A fake runner: a shell script with `body`, first on the path the app hands to the runner. */
async function fake(body) {
  const file = next("fake");
  await writeFile(file, `#!/bin/sh\n${body}\n`);
  await chmod(file, 0o755);
  return file;
}

/** A fake runner that works on both platforms: node running a script. */
async function fakeNode(body) {
  const script = `${next("fake")}.mjs`;
  await writeFile(script, body);
  return { bin: process.execPath, binArgs: [script] };
}

const noFind = async () => null;
/** What readCodexAccount resolves with for a signed in Codex. */
const signedIn = async () => ({ account: { type: "chatgpt" }, limits: null });

test("signed in and answering", posixOnly, async () => {
  const s = await checkRunner({
    runner: "claude_code",
    bin: await fake("echo OK"),
  });
  assert.deepEqual([s.signedIn, s.testOk, s.detail], [true, true, "ok"]);
  assert.equal(s.runner, "claude_code");
  assert.ok(Number.isFinite(Date.parse(s.checkedAt)));
});

test("signed in and answering on both platforms", async () => {
  const s = await checkRunner({
    runner: "codex",
    readAccount: signedIn,
    ...(await fakeNode('console.log("OK");')),
  });
  assert.deepEqual(
    [s.runner, s.signedIn, s.testOk, s.detail],
    ["codex", true, true, "ok"],
  );
});

test("missing binary", async () => {
  const s = await checkRunner({
    runner: "claude_code",
    bin: path.join(scratch, "nope", "claude"),
  });
  assert.equal(s.detail, "not_installed");
  assert.deepEqual([s.signedIn, s.testOk], [false, false]);
});

test("no binary found on this computer", async () => {
  for (const runner of ["claude_code", "codex"]) {
    const s = await checkRunner({ runner, find: noFind });
    assert.equal(s.detail, "not_installed", runner);
    assert.equal(s.testOk, false, runner);
  }
});

test("hangs past the timeout", posixOnly, async () => {
  const started = Date.now();
  const s = await checkRunner({
    runner: "codex",
    bin: await fake("sleep 5"),
    timeoutMs: 200,
  });
  assert.equal(s.detail, "timeout");
  assert.deepEqual([s.signedIn, s.testOk], [false, false]);
  assert.ok(Date.now() - started < 3000, "returns soon after the timeout");
});

test("hangs past the timeout on both platforms", async () => {
  const started = Date.now();
  const s = await checkRunner({
    runner: "claude_code",
    timeoutMs: 300,
    ...(await fakeNode("setTimeout(() => {}, 20000);")),
  });
  assert.equal(s.detail, "timeout");
  assert.ok(Date.now() - started < 5000);
});

test("a timeout also stops what the runner started", posixOnly, async () => {
  const pidFile = next("pid");
  const bin = await fake(`sleep 30 &\necho $! > "${pidFile}"\nwait`);
  const s = await checkRunner({
    runner: "claude_code",
    bin,
    timeoutMs: 2500,
  });
  assert.equal(s.detail, "timeout");
  const pid = Number((await readFile(pidFile, "utf8")).trim());
  assert.ok(pid > 0);
  let alive = true;
  for (let i = 0; i < 40 && alive; i++) {
    try {
      process.kill(pid, 0);
      await new Promise((r) => setTimeout(r, 50));
    } catch {
      alive = false;
    }
  }
  assert.equal(alive, false, "the helper process was left running");
});

test("answers something else", posixOnly, async () => {
  const s = await checkRunner({
    runner: "claude_code",
    bin: await fake("echo 'Please log in'"),
  });
  assert.equal(s.detail, "test_failed");
  assert.deepEqual([s.signedIn, s.testOk], [false, false]);
});

test("OK is a word, not letters inside another word", posixOnly, async () => {
  // "token" and "broken" both contain the letters OK.
  for (const said of [
    "OAuth token has expired. Please run /login",
    "The session is broken",
  ]) {
    const s = await checkRunner({
      runner: "claude_code",
      bin: await fake(`echo '${said}'`),
    });
    assert.equal(s.detail, "test_failed", said);
    assert.equal(s.testOk, false, said);
  }
});

test("the answer is trimmed and read in any case", posixOnly, async () => {
  for (const said of ["ok", "  OK.  ", "Ok!\n\n", "Sure. OK"]) {
    const s = await checkRunner({
      runner: "claude_code",
      bin: await fake(`printf '%s\\n\\n' '${said}'`),
    });
    assert.equal(s.testOk, true, JSON.stringify(said));
    assert.equal(s.detail, "ok", JSON.stringify(said));
  }
});

test(
  "an answer from a runner that failed does not pass",
  posixOnly,
  async () => {
    const s = await checkRunner({
      runner: "claude_code",
      bin: await fake("echo OK\nexit 1"),
    });
    assert.equal(s.detail, "test_failed");
    assert.equal(s.testOk, false);
  },
);

test("a runner that cannot be started is not a pass", posixOnly, async () => {
  const file = next("noexec");
  await writeFile(file, "#!/bin/sh\necho OK\n");
  await chmod(file, 0o644);
  const s = await checkRunner({ runner: "claude_code", bin: file });
  assert.equal(s.testOk, false);
  assert.notEqual(s.detail, "ok");
});

test("a runner that talks without end is stopped", posixOnly, async () => {
  const s = await checkRunner({
    runner: "claude_code",
    bin: await fake("yes OK"),
    timeoutMs: 20000,
  });
  assert.equal(s.detail, "test_failed");
  assert.equal(s.testOk, false);
});

test(
  "each runner is asked the test question its own way",
  posixOnly,
  async () => {
    const claudeArgs = next("args");
    await checkRunner({
      runner: "claude_code",
      bin: await fake(`printf '%s\\n' "$@" > "${claudeArgs}"\necho OK`),
    });
    assert.deepEqual(
      (await readFile(claudeArgs, "utf8")).trimEnd().split("\n"),
      ["-p", TEST_PROMPT, "--output-format", "text"],
    );
    const codexArgs = next("args");
    await checkRunner({
      runner: "codex",
      readAccount: signedIn,
      bin: await fake(`printf '%s\\n' "$@" > "${codexArgs}"\necho OK`),
    });
    const codex = (await readFile(codexArgs, "utf8")).trimEnd().split("\n");
    assert.equal(codex[0], "exec");
    assert.equal(codex.at(-1), TEST_PROMPT);
    assert.equal(TEST_PROMPT, "Reply with the single word OK.");
  },
);

test("the runner gets only PATH and HOME", posixOnly, async () => {
  const seen = next("env");
  process.env.SS_T18_CANARY = "should-not-leak";
  process.env.ANTHROPIC_API_KEY = "sk-fake-not-a-real-key";
  try {
    const s = await checkRunner({
      runner: "claude_code",
      bin: await fake(`/usr/bin/env > "${seen}"\necho OK`),
    });
    assert.equal(s.detail, "ok");
  } finally {
    delete process.env.SS_T18_CANARY;
    delete process.env.ANTHROPIC_API_KEY;
  }
  const lines = (await readFile(seen, "utf8")).split("\n").filter(Boolean);
  // The shell that runs the fake adds a few of its own.
  const shellOwn = new Set(["PWD", "OLDPWD", "SHLVL", "_"]);
  const names = lines
    .map((line) => line.split("=")[0])
    .filter((name) => !shellOwn.has(name))
    .sort();
  assert.deepEqual(names, ["HOME", "PATH"]);
  const text = lines.join("\n");
  assert.ok(!text.includes("should-not-leak"));
  assert.ok(!text.includes("sk-fake"));
  assert.ok(lines.some((l) => l === `HOME=${os.homedir()}`));
});

test("on Windows the runner gets USERPROFILE and the system variables, never a key", async () => {
  const seen = next("env");
  const { bin, binArgs } = await fakeNode(
    `import { writeFileSync } from "node:fs";\nwriteFileSync(${JSON.stringify(seen)}, JSON.stringify(Object.keys(process.env).map((k) => k.toUpperCase()).sort()));\nconsole.log("OK");`,
  );
  const s = await checkRunner({
    runner: "claude_code",
    bin,
    binArgs,
    platform: "win32",
    home: "C:\\Users\\ada",
    env: {
      PATH: process.env.PATH,
      USERPROFILE: "C:\\Users\\ada",
      // Windows spells these any way it likes: they are found without regard to case.
      SYSTEMROOT: "C:\\Windows",
      windir: "C:\\Windows",
      Temp: "C:\\Users\\ada\\AppData\\Local\\Temp",
      TMP: "C:\\Users\\ada\\AppData\\Local\\Temp",
      APPDATA: "C:\\Users\\ada\\AppData\\Roaming",
      LOCALAPPDATA: "C:\\Users\\ada\\AppData\\Local",
      SECRET: "x",
      ANTHROPIC_API_KEY: "sk-fake-not-a-real-key",
      OPENAI_API_KEY: "sk-fake-not-a-real-key",
      CODEX_API_KEY: "sk-fake-not-a-real-key",
      GITHUB_TOKEN: "ghp-fake",
    },
  });
  assert.equal(s.detail, "ok");
  const names = JSON.parse(await readFile(seen, "utf8"));
  for (const wanted of [
    "PATH",
    "USERPROFILE",
    "SYSTEMROOT",
    "WINDIR",
    "TEMP",
    "TMP",
    "APPDATA",
    "LOCALAPPDATA",
  ])
    assert.ok(names.includes(wanted), `${wanted} is passed`);
  for (const leaked of [
    "SECRET",
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "GITHUB_TOKEN",
    "HOME",
  ])
    assert.ok(!names.includes(leaked), `${leaked} is not passed`);
});

test(
  "only the verdict comes back, never what the runner said",
  posixOnly,
  async () => {
    const said =
      "Please log in to account person@example.test with key sk-ant-abc";
    const logged = [];
    const originals = {};
    for (const method of ["log", "info", "warn", "error", "debug"]) {
      originals[method] = console[method];
      console[method] = (...args) => logged.push(args.join(" "));
    }
    let s;
    try {
      s = await checkRunner({
        runner: "claude_code",
        bin: await fake(`echo '${said}'\necho '${said}' 1>&2`),
      });
    } finally {
      Object.assign(console, originals);
    }
    assert.deepEqual(Object.keys(s).sort(), [
      "checkedAt",
      "detail",
      "runner",
      "signedIn",
      "testOk",
    ]);
    assert.ok(!JSON.stringify(s).includes("sk-ant"));
    assert.ok(!JSON.stringify(s).includes("person@example.test"));
    assert.deepEqual(logged, []);
  },
);

test("an unknown runner is refused", async () => {
  await assert.rejects(() => checkRunner({ runner: "gemini" }), /runner/);
});

// ---- the Codex sign-in -----------------------------------------------------------------------------------------
// The test runs first. A passing test is `ok` whatever the file login says (a Codex that keeps its login in the keychain
// has no file login and works). Only a failed test makes the app look at the login.

/** A fake runner (node, so it runs on both platforms) that answers `answer` and leaves a file behind when started. */
async function marked(answer = "OK") {
  const marker = next("started");
  const fakeRunner = await fakeNode(
    `import { writeFileSync } from "node:fs";\nwriteFileSync(${JSON.stringify(marker)}, "started");\nconsole.log(${JSON.stringify(answer)});`,
  );
  const started = () =>
    readFile(marker, "utf8").then(
      () => true,
      () => false,
    );
  return { ...fakeRunner, started };
}

/** A readAccount that counts how often it is asked. */
function counted(result) {
  const calls = [];
  const readAccount = async (binary, options) => {
    calls.push({ binary, options });
    if (result instanceof Error) throw result;
    return result;
  };
  return { readAccount, calls };
}

test("no file login but the test passes gives ok, and the login is never read", async () => {
  for (const result of [{ account: null }, { account: undefined }]) {
    const { bin, binArgs, started } = await marked("OK");
    const { readAccount, calls } = counted(result);
    const s = await checkRunner({ runner: "codex", bin, binArgs, readAccount });
    assert.deepEqual([s.signedIn, s.testOk, s.detail], [true, true, "ok"]);
    assert.equal(await started(), true);
    assert.equal(calls.length, 0, "a passing test needs no login read");
  }
});

test("no file login and the test fails gives not_signed_in", async () => {
  for (const result of [{ account: null }, { account: undefined }]) {
    const { bin, binArgs, started } = await marked("Please log in");
    const { readAccount, calls } = counted(result);
    const s = await checkRunner({ runner: "codex", bin, binArgs, readAccount });
    assert.equal(s.detail, "not_signed_in");
    assert.deepEqual([s.signedIn, s.testOk], [false, false]);
    assert.equal(await started(), true, "the CLI was run first");
    assert.equal(calls.length, 1);
  }
});

test("a file login and the test fails gives test_failed", async () => {
  const { bin, binArgs } = await marked("Rate limit reached");
  const { readAccount, calls } = counted({ account: { type: "chatgpt" } });
  const s = await checkRunner({ runner: "codex", bin, binArgs, readAccount });
  assert.equal(s.detail, "test_failed");
  // A login was found, so the computer is signed in; only the test failed.
  assert.deepEqual([s.signedIn, s.testOk], [true, false]);
  assert.equal(calls.length, 1);
});

test("a login read that fails tells nothing, so the failed test stands", async () => {
  const { bin, binArgs } = await marked("Please log in");
  const { readAccount } = counted(
    new Error("Codex closed the connection. Update Codex and try again."),
  );
  const s = await checkRunner({ runner: "codex", bin, binArgs, readAccount });
  assert.equal(s.detail, "test_failed");
});

test("the login is read from the program the check ran, with the clean environment and a bounded wait", async () => {
  const { bin, binArgs } = await marked("Please log in");
  const { readAccount, calls } = counted({ account: null });
  process.env.OPENAI_API_KEY = "sk-fake-not-a-real-key";
  try {
    await checkRunner({
      runner: "codex",
      bin,
      binArgs,
      timeoutMs: 3000,
      readAccount,
    });
  } finally {
    delete process.env.OPENAI_API_KEY;
  }
  assert.equal(calls.length, 1);
  assert.equal(calls[0].binary, bin);
  assert.ok(!("OPENAI_API_KEY" in calls[0].options.env));
  assert.ok(calls[0].options.deadlineMs <= 3000);
});

test("Claude Code's sign-in is never read: a signed out Claude Code is a failed test", async () => {
  const { bin, binArgs } = await marked("Please log in");
  const { readAccount, calls } = counted({ account: null });
  const s = await checkRunner({
    runner: "claude_code",
    bin,
    binArgs,
    readAccount,
  });
  assert.equal(calls.length, 0);
  assert.equal(s.detail, "test_failed");
});

test("a timeout is a timeout: the login is not read", async () => {
  const { readAccount, calls } = counted({ account: null });
  const s = await checkRunner({
    runner: "codex",
    timeoutMs: 300,
    readAccount,
    ...(await fakeNode("setTimeout(() => {}, 20000);")),
  });
  assert.equal(s.detail, "timeout");
  assert.equal(calls.length, 0);
});

// ---- when the check runs ---------------------------------------------------------------------------------------

function clock(start = Date.parse("2026-12-10T08:00:00Z")) {
  const c = { at: start, advance: (ms) => (c.at += ms), now: () => c.at };
  return c;
}

function fakeTimers() {
  const jobs = new Map();
  let id = 0;
  return {
    setInterval: (fn, ms) => {
      jobs.set(++id, { fn, ms });
      return id;
    },
    clearInterval: (handle) => jobs.delete(handle),
    jobs,
    fire: () => {
      for (const job of jobs.values()) job.fn();
    },
  };
}

function counting(clk, detail = "ok") {
  const calls = [];
  const check = async ({ runner }) => {
    calls.push(runner);
    return {
      runner,
      signedIn: detail === "ok",
      testOk: detail === "ok",
      checkedAt: new Date(clk.now()).toISOString(),
      detail,
    };
  };
  return { check, calls };
}

test("nothing is known until the first check has run", async () => {
  const clk = clock();
  const { check } = counting(clk);
  const service = createAiRunnerService({ check, now: clk.now });
  assert.equal(service.latest(), null);
  await assert.rejects(() => service.checkAi());
  await service.refresh();
  assert.equal(service.latest().detail, "ok");
  assert.equal((await service.checkAi()).testOk, true);
});

test("opening Connections re-checks only when the last result is older than 10 minutes", async () => {
  const clk = clock();
  const { check, calls } = counting(clk);
  const service = createAiRunnerService({ check, now: clk.now });
  await service.ensureFresh();
  await service.ensureFresh();
  assert.equal(calls.length, 1);
  clk.advance(9 * 60_000 + 59_000);
  await service.ensureFresh();
  assert.equal(calls.length, 1);
  clk.advance(2_000);
  await service.ensureFresh();
  assert.equal(calls.length, 2);
});

test("the first-run step asks for a fresh check every time", async () => {
  const clk = clock();
  const { check, calls } = counting(clk);
  const service = createAiRunnerService({ check, now: clk.now });
  await service.refresh();
  await service.refresh();
  assert.equal(calls.length, 2);
});

test("two askers at once share one check", async () => {
  const clk = clock();
  let release;
  const gate = new Promise((r) => (release = r));
  let calls = 0;
  const check = async ({ runner }) => {
    calls += 1;
    await gate;
    return {
      runner,
      signedIn: true,
      testOk: true,
      checkedAt: new Date(clk.now()).toISOString(),
      detail: "ok",
    };
  };
  const service = createAiRunnerService({ check, now: clk.now });
  const a = service.refresh();
  const b = service.ensureFresh();
  release();
  const [first, second] = await Promise.all([a, b]);
  assert.equal(calls, 1);
  assert.deepEqual(first, second);
});

test("it checks at once when it starts, then every 30 minutes, until stopped", async () => {
  const clk = clock();
  const { check, calls } = counting(clk);
  const timers = fakeTimers();
  const service = createAiRunnerService({ check, now: clk.now, timers });
  service.start();
  await service.refresh().catch(() => {});
  assert.ok(calls.length >= 1);
  const [{ ms }] = [...timers.jobs.values()];
  assert.equal(ms, 30 * 60_000);
  const before = calls.length;
  timers.fire();
  await new Promise((r) => setImmediate(r));
  assert.equal(calls.length, before + 1);
  service.stop();
  assert.equal(timers.jobs.size, 0);
});

test("a timer tick that fails does not stop the timer or throw", async () => {
  const clk = clock();
  const timers = fakeTimers();
  let n = 0;
  const check = async () => {
    n += 1;
    if (n > 1) throw new Error("boom");
    return {
      runner: "claude_code",
      signedIn: true,
      testOk: true,
      checkedAt: new Date(clk.now()).toISOString(),
      detail: "ok",
    };
  };
  const service = createAiRunnerService({ check, now: clk.now, timers });
  await service.refresh();
  service.start();
  timers.fire();
  await new Promise((r) => setImmediate(r));
  assert.equal(timers.jobs.size, 1);
  // The last good answer is kept for the heartbeat.
  assert.equal(service.latest().detail, "ok");
  service.stop();
});

test("the runner is read each time, so a change in settings is followed", async () => {
  const clk = clock();
  const { check, calls } = counting(clk);
  let runner = "claude_code";
  const service = createAiRunnerService({
    check,
    now: clk.now,
    getRunner: () => runner,
  });
  await service.refresh();
  runner = "codex";
  await service.refresh();
  assert.deepEqual(calls, ["claude_code", "codex"]);
  // A runner the app does not know falls back to the default one.
  runner = "gemini";
  await service.refresh();
  assert.equal(calls.at(-1), "claude_code");
});

test("a result for the old runner is not served after the runner changes", async () => {
  const clk = clock();
  const { check, calls } = counting(clk);
  let runner = "claude_code";
  const service = createAiRunnerService({
    check,
    now: clk.now,
    getRunner: () => runner,
  });
  await service.ensureFresh();
  runner = "codex";
  await service.ensureFresh();
  assert.deepEqual(calls, ["claude_code", "codex"]);
});
