import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { fileURLToPath } from "node:url";

// Unsigned (ad-hoc) Mac apps lose access to their own Keychain items on every
// release, which signed the owner out after every update. Every Mac native host
// is built without the system keyring (secrets in owner-only files). The build
// workflow that picked those flags was removed in the first cut, so this test
// only pins the host source: it must keep carrying the two storage markers a
// future release build can grep for.

const cargoTomlPath = fileURLToPath(
  new URL("../src-tauri/Cargo.toml", import.meta.url),
);
const markerSourcePath = fileURLToPath(
  new URL("../src-tauri/src/app_state_keyring.rs", import.meta.url),
);

test("the host source carries exactly the markers a release build looks for", async () => {
  const [source, cargo] = await Promise.all([
    readFile(markerSourcePath, "utf8"),
    readFile(cargoTomlPath, "utf8"),
  ]);
  assert.match(
    source,
    /if cfg!\(feature = "system-keyring"\) \{\s+"colony-secret-storage=keychain"\s+\} else \{\s+"colony-secret-storage=file"\s+\}/u,
  );
  // The flag only matters because the keyring is a default feature.
  assert.match(cargo, /^default = \["system-keyring"\]$/mu);
});
