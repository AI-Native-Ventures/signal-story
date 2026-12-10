import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  KEYRING_FREE_MARKER,
  KEYRING_MARKERS,
  assertHostWithoutKeyring,
  e2eHostPath,
  keyringProblem,
} from "./ss-e2e-host.mjs";

const filler = Buffer.from("....binary....");
const host = (...parts) => Buffer.concat([filler, ...parts.map(Buffer.from)]);

test("a host that says it has no key store and carries none is accepted", () => {
  assert.equal(
    keyringProblem(
      host(KEYRING_FREE_MARKER, "_SecKeychainFindGenericPassword"),
    ),
    null,
    "the key rescue import is in both builds and is not a marker",
  );
});

test("each marker of the OS key store alone refuses the host", () => {
  for (const marker of KEYRING_MARKERS) {
    const problem = keyringProblem(host(KEYRING_FREE_MARKER, marker));
    assert.ok(problem?.includes(marker), marker);
  }
});

test("a binary that never says it is keyring-free is refused too", () => {
  assert.match(keyringProblem(host("nothing here")) ?? "", /keyring-free/);
});

test("launching refuses a default-feature host by reading it, and says what to rebuild", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "ss-host-"));
  try {
    const bad = path.join(dir, "colony-native-host");
    writeFileSync(
      bad,
      host(
        "colony-secret-storage=keychain",
        "_SecItemCopyMatching",
        "keyring entry: ",
      ),
    );
    assert.throws(
      () => assertHostWithoutKeyring(bad),
      /Refusing to launch.*SecItemCopyMatching.*pnpm -C desktop build:ss-e2e-host/s,
    );
    const good = path.join(dir, "good-host");
    writeFileSync(good, host(KEYRING_FREE_MARKER));
    assertHostWithoutKeyring(good);
    assert.throws(
      () => assertHostWithoutKeyring(path.join(dir, "missing")),
      /does not exist.*build:ss-e2e-host/s,
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a real default-feature host, when one is given, is refused", {
  skip: !process.env.SS_E2E_DEFAULT_HOST_FOR_TEST,
}, () => {
  assert.throws(
    () => assertHostWithoutKeyring(process.env.SS_E2E_DEFAULT_HOST_FOR_TEST),
    /Refusing to launch/,
  );
});

test("the dedicated host lives in a target directory of its own", () => {
  assert.match(
    e2eHostPath({}).split(path.sep).join("/"),
    /\/target\/ss-e2e-host\/debug\/colony-native-host/,
  );
  assert.equal(
    e2eHostPath({ SS_E2E_HOST_TARGET_DIR: "/somewhere/else" }),
    path.join("/somewhere/else", "debug", path.basename(e2eHostPath({}))),
  );
});
