// The native host the real-app Signal Story checks launch, and the guard that keeps a Keychain prompt away from them.
//
// A host built with the default `system-keyring` feature reads the OS key store (agent secrets, boot migrations) even
// when BUZZ_PRIVATE_KEY is set, and every rebuilt binary has a new signature, so macOS asks the owner again each time.
// So the checks use a host built WITHOUT that feature, in a target directory of its own (a later ordinary build cannot
// overwrite it), and the launcher reads the binary and refuses one that carries the key store.
//
//   node scripts/ss-e2e-host.mjs build     build it (cargo --no-default-features --features electron-host)
//   node scripts/ss-e2e-host.mjs check [path]   check a binary (default: the dedicated one)
//
// SS_E2E_HOST_TARGET_DIR moves the dedicated target directory (default: <repo>/target/ss-e2e-host).
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const desktopRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

/** Only a `system-keyring` build carries any of these. (SecKeychainFindGenericPassword is in both: key rescue.) */
export const KEYRING_MARKERS = [
  "SecItemCopyMatching",
  "keyring entry:",
  "colony-secret-storage=keychain",
];
/** Printed at boot by a build without the key store, and by no other. */
export const KEYRING_FREE_MARKER = "colony-secret-storage=file";

export function e2eHostTargetDir(env = process.env) {
  return (
    env.SS_E2E_HOST_TARGET_DIR ??
    path.resolve(desktopRoot, "..", "target", "ss-e2e-host")
  );
}

export function e2eHostPath(env = process.env) {
  const name =
    process.platform === "win32"
      ? "colony-native-host.exe"
      : "colony-native-host";
  return path.join(e2eHostTargetDir(env), "debug", name);
}

/** Why this binary must not be launched, or null when it is a host without the key store. */
export function keyringProblem(binary) {
  const found = KEYRING_MARKERS.filter((marker) => binary.includes(marker));
  if (found.length > 0) {
    return `it carries the OS key store (found ${found.map((marker) => `"${marker}"`).join(", ")})`;
  }
  if (!binary.includes(KEYRING_FREE_MARKER)) {
    return `it does not carry "${KEYRING_FREE_MARKER}", so it is not a host this check can tell is keyring-free`;
  }
  return null;
}

const REBUILD =
  "Rebuild it without the system keyring with `pnpm -C desktop build:ss-e2e-host` " +
  "(cargo build --no-default-features --features electron-host --bin colony-native-host, into its own target directory), " +
  "and leave COLONY_NATIVE_HOST unset to use that one.";

/** Throws unless the file at `file` is a host without the key store. Reads the binary: a flag cannot be trusted. */
export function assertHostWithoutKeyring(file) {
  if (!file || !existsSync(file)) {
    throw new Error(
      `The native host for the real-app checks does not exist: ${file ?? "unset"}. ${REBUILD}`,
    );
  }
  const problem = keyringProblem(readFileSync(file));
  if (problem) {
    throw new Error(
      `Refusing to launch ${file}: ${problem}. A launch of it can ask the owner for the macOS Keychain password. ${REBUILD}`,
    );
  }
}

export function buildE2eHost(env = process.env) {
  const result = spawnSync(
    "cargo",
    [
      "build",
      "--no-default-features",
      "--features",
      "electron-host",
      "--bin",
      "colony-native-host",
    ],
    {
      cwd: path.join(desktopRoot, "src-tauri"),
      env: { ...env, CARGO_TARGET_DIR: e2eHostTargetDir(env) },
      stdio: "inherit",
    },
  );
  if (result.status !== 0) throw new Error("cargo build failed");
  assertHostWithoutKeyring(e2eHostPath(env));
  return e2eHostPath(env);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [command, file] = process.argv.slice(2);
  try {
    if (command === "build") {
      console.log(buildE2eHost());
    } else if (command === "check") {
      assertHostWithoutKeyring(file ?? e2eHostPath());
      console.log("ok: no key store in", file ?? e2eHostPath());
    } else {
      console.error("usage: ss-e2e-host.mjs build | check [path]");
      process.exitCode = 2;
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
