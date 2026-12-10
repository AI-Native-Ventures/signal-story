// Starts a local Signal Story relay for the real-app end to end checks: the real buzz-relay binary on a free loopback
// port, against a Postgres and Redis the caller provides, with the test-only endpoints on (SS_TEST_ENDPOINTS=1, which
// the relay itself refuses outside SS_ENV=dev). The first admin is created with the relay's own `ss-bootstrap-admin`.
//
//   SS_E2E_RELAY_BIN     path to the built buzz-relay binary
//   SS_E2E_DATABASE_URL  a database with the schema applied (./bin/pgschema apply, then scripts/reconcile-schema-after-pgschema.sql);
//                        one per run, never a shared one
//   SS_E2E_REDIS_URL     a Redis (default redis://127.0.0.1:6379)
import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { createServer } from "node:net";

export type LocalRelay = {
  /** `http://127.0.0.1:<port>`, also the relay's SS_PUBLIC_ORIGIN. */
  url: string;
  /** The newest sign-in mail for `to`, read from the test endpoint. */
  lastMail(to: string): Promise<{
    to: string;
    subject: string;
    link: string | null;
    text: string;
  }>;
  /**
   * Add another Everything admin straight into this run's own test database (the relay has no route that creates an
   * admin, and `ss-bootstrap-admin` only works while there is none). Another address has its own 30 second link gap,
   * so two checks in one run do not trip each other's `too_soon`. Test database only.
   */
  addAdmin(email: string, name: string): void;
  log(): string;
  stop(): Promise<void>;
};

function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      const port = typeof address === "object" && address ? address.port : 0;
      server.close(() => resolve(port));
    });
  });
}

function required(name: string): string {
  const value = process.env[name];
  if (!value)
    throw new Error(`${name} must be set to run the sign-in end to end check`);
  return value;
}

export async function startLocalRelay(options: {
  adminEmail: string;
  adminName: string;
}): Promise<LocalRelay> {
  const bin = required("SS_E2E_RELAY_BIN");
  const databaseUrl = required("SS_E2E_DATABASE_URL");
  const port = await freePort();
  const origin = `http://127.0.0.1:${port}`;
  const env = {
    ...(process.env as Record<string, string>),
    DATABASE_URL: databaseUrl,
    REDIS_URL: process.env.SS_E2E_REDIS_URL ?? "redis://127.0.0.1:6379",
    BUZZ_BIND_ADDR: `127.0.0.1:${port}`,
    RELAY_URL: `ws://127.0.0.1:${port}`,
    SS_ENV: "dev",
    SS_TEST_ENDPOINTS: "1",
    SS_PUBLIC_ORIGIN: origin,
    SS_MAIL_FROM: "Signal Story <no-reply@example.invalid>",
    // A throwaway key for this run only: it seals the stored emails and tokens, nothing else.
    COLONY_ACCOUNT_KEK: randomBytes(32).toString("base64"),
    // The relay needs an identity key to start, and a storage backend only for repository traffic, which this run
    // never uses (no object store to probe).
    BUZZ_RELAY_PRIVATE_KEY: randomBytes(32).toString("hex"),
    BUZZ_GIT_CONFORMANCE_PROBE: "false",
  };

  const lines: string[] = [];
  const child: ChildProcess = spawn(bin, [], {
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  const keep = (chunk: Buffer) => {
    lines.push(...chunk.toString("utf8").split("\n"));
    if (lines.length > 400) lines.splice(0, lines.length - 400);
  };
  child.stdout?.on("data", keep);
  child.stderr?.on("data", keep);
  let exited = false;
  child.once("exit", () => {
    exited = true;
  });

  const stop = async () => {
    if (exited) return;
    child.kill("SIGTERM");
    await new Promise<void>((resolve) => {
      const timer = setTimeout(() => {
        child.kill("SIGKILL");
        resolve();
      }, 10_000);
      child.once("exit", () => {
        clearTimeout(timer);
        resolve();
      });
    });
  };

  try {
    const deadline = Date.now() + 90_000;
    for (;;) {
      if (exited)
        throw new Error(`relay exited during start:\n${lines.join("\n")}`);
      const up = await fetch(`${origin}/api/ss/test/last-mail`).then(
        () => true,
        () => false,
      );
      if (up) break;
      if (Date.now() > deadline)
        throw new Error(`relay did not start in 90s:\n${lines.join("\n")}`);
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
    const boot = spawnSync(
      bin,
      [
        "ss-bootstrap-admin",
        "--email",
        options.adminEmail,
        "--name",
        options.adminName,
      ],
      { env, encoding: "utf8" },
    );
    if (boot.status !== 0) {
      throw new Error(
        `ss-bootstrap-admin failed (${boot.status}): ${boot.stderr}${boot.stdout}`,
      );
    }
  } catch (error) {
    await stop();
    throw error;
  }

  return {
    url: origin,
    log: () => lines.join("\n"),
    stop,
    addAdmin(email, name) {
      const insert = spawnSync(
        "psql",
        [
          databaseUrl,
          "-v",
          "ON_ERROR_STOP=1",
          "-v",
          `email=${email.toLowerCase()}`,
          "-v",
          `name=${name}`,
        ],
        {
          input:
            "insert into ss_admins (email, name, role) values (:'email', :'name', 'everything');\n",
          encoding: "utf8",
        },
      );
      if (insert.status !== 0) {
        throw new Error(
          `could not add admin ${email}: ${insert.stderr}${insert.stdout}`,
        );
      }
    },
    async lastMail(to) {
      const response = await fetch(
        `${origin}/api/ss/test/last-mail?to=${encodeURIComponent(to)}`,
      );
      if (!response.ok)
        throw new Error(`no mail for ${to}: ${response.status}`);
      return (await response.json()) as {
        to: string;
        subject: string;
        link: string | null;
        text: string;
      };
    },
  };
}
