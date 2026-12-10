// The device key: created once by the host, reused on every call, always 64 hex characters, never an ephemeral key.
import assert from "node:assert/strict";
import test from "node:test";
import { DeviceKeyError, createDeviceKey } from "./deviceKey.ts";

const PUBKEY = "ab".repeat(32);

function host(identity) {
  const calls = [];
  const invoke = async (command, args) => {
    calls.push({ command, args });
    if (command === "get_identity") {
      if (identity instanceof Error) throw identity;
      return identity;
    }
    if (command === "ss_sign_auth_token") return "c".repeat(128);
    throw new Error(`unexpected command ${command}`);
  };
  return { invoke, calls };
}

const stored = {
  pubkey: PUBKEY,
  display_name: "npub1abc",
  storage: "system-keyring",
  lost: false,
  locked: false,
  reset_failed: false,
};

test("the key comes from the host once and is reused for every later call", async () => {
  const { invoke, calls } = host(stored);
  const key = createDeviceKey(invoke);
  const first = await key.get();
  const second = await key.get();
  const third = await key.get();
  assert.equal(first.publicKey, PUBKEY);
  assert.equal(first.storage, "system-keyring");
  assert.deepEqual(second, first);
  assert.deepEqual(third, first);
  assert.equal(calls.filter((c) => c.command === "get_identity").length, 1);
});

test("two calls at once share one read of the host", async () => {
  const { invoke, calls } = host(stored);
  const key = createDeviceKey(invoke);
  const [a, b] = await Promise.all([key.get(), key.get()]);
  assert.equal(a.publicKey, b.publicKey);
  assert.equal(calls.length, 1);
});

test("the public key is 64 lower-case hex characters", async () => {
  const key = await createDeviceKey(host(stored).invoke).get();
  assert.match(key.publicKey, /^[0-9a-f]{64}$/);
  for (const bad of [
    "",
    "AB".repeat(32),
    "ab".repeat(31),
    "zz".repeat(32),
    7,
    null,
  ]) {
    await assert.rejects(
      createDeviceKey(host({ ...stored, pubkey: bad }).invoke).get(),
      (error) => error instanceof DeviceKeyError && error.reason === "invalid",
    );
  }
});

test("a lost, locked, half-reset or ephemeral key is never handed out", async () => {
  for (const patch of [
    { lost: true },
    { locked: true },
    { reset_failed: true },
    { storage: "ephemeral" },
  ]) {
    await assert.rejects(
      createDeviceKey(host({ ...stored, ...patch }).invoke).get(),
      (error) =>
        error instanceof DeviceKeyError && error.reason === "needs_recovery",
      JSON.stringify(patch),
    );
  }
});

test("a failed read is not remembered", async () => {
  let fail = true;
  const calls = [];
  const invoke = async (command) => {
    calls.push(command);
    if (fail) throw new Error("host not ready");
    return stored;
  };
  const key = createDeviceKey(invoke);
  await assert.rejects(
    key.get(),
    (error) =>
      error instanceof DeviceKeyError && error.reason === "unavailable",
  );
  fail = false;
  assert.equal((await key.get()).publicKey, PUBKEY);
  assert.equal(calls.length, 2);
});

test("an unknown storage name is refused", async () => {
  await assert.rejects(
    createDeviceKey(host({ ...stored, storage: "cloud" }).invoke).get(),
    (error) => error instanceof DeviceKeyError && error.reason === "invalid",
  );
});

test("the auth token is signed by the host and only a 128 hex signature is accepted", async () => {
  const { invoke, calls } = host(stored);
  const key = createDeviceKey(invoke);
  const token = "t".repeat(43);
  assert.equal(await key.signAuthToken(token), "c".repeat(128));
  assert.deepEqual(calls.at(-1), {
    command: "ss_sign_auth_token",
    args: { token },
  });
  await assert.rejects(
    createDeviceKey(async () => "not a signature").signAuthToken(token),
    (error) => error instanceof DeviceKeyError && error.reason === "invalid",
  );
});

const refusedAsNotSecure = (error) =>
  error instanceof DeviceKeyError && error.reason === "not_secure";

test("a key kept in a plain file is refused everywhere, packaged or not", async () => {
  for (const isPackaged of [() => true, () => false, undefined]) {
    await assert.rejects(
      createDeviceKey(host({ ...stored, storage: "local-file" }).invoke, {
        isPackaged,
      }).get(),
      refusedAsNotSecure,
    );
  }
});

test("a key from the environment is refused in a packaged app and accepted in development", async () => {
  const fromEnvironment = host({ ...stored, storage: "environment" }).invoke;
  // Packaged, unknown and a failed answer all mean refuse.
  for (const isPackaged of [
    () => true,
    undefined,
    async () => {
      throw new Error("no bridge");
    },
  ]) {
    await assert.rejects(
      createDeviceKey(fromEnvironment, { isPackaged }).get(),
      refusedAsNotSecure,
    );
  }
  const key = await createDeviceKey(fromEnvironment, {
    isPackaged: async () => false,
  }).get();
  assert.equal(key.storage, "environment");
  assert.equal(key.publicKey, PUBKEY);
});

test("the OS key store is accepted in a packaged app", async () => {
  const key = await createDeviceKey(host(stored).invoke, {
    isPackaged: () => true,
  }).get();
  assert.equal(key.storage, "system-keyring");
});

test("a private key never appears in what the module returns", async () => {
  const key = await createDeviceKey(
    host({ ...stored, nsec: "nsec1secret", secretKeyHex: "11".repeat(32) })
      .invoke,
  ).get();
  assert.deepEqual(Object.keys(key).sort(), ["publicKey", "storage"]);
});
