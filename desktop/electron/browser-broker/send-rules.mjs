import { randomUUID } from "node:crypto";
import { mkdir, open, readFile, rename, unlink } from "node:fs/promises";
import path from "node:path";

const STATE_VERSION = 1;
const MAX_BUSINESSES = 256;
const MAX_ORIGINS_PER_BUSINESS = 128;

function isRecord(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function checkedBusinessId(value) {
  const hasControlCharacter =
    typeof value === "string" &&
    Array.from(value).some((character) => {
      const point = character.codePointAt(0) ?? 0;
      return point < 32 || point === 127;
    });
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    value.length > 256 ||
    value.trim() !== value ||
    hasControlCharacter
  )
    throw new TypeError("Invalid browser send-rule business id.");
  return value;
}

/** Accept only canonical HTTP(S) origins with no credentials, path or query. */
export function normalizeBrowserSendRuleOrigin(value) {
  if (typeof value !== "string" || value.length > 2048) {
    throw new TypeError("Invalid browser send-rule origin.");
  }
  let url;
  try {
    url = new URL(value);
  } catch {
    throw new TypeError("Invalid browser send-rule origin.");
  }
  if (
    !["http:", "https:"].includes(url.protocol) ||
    url.username ||
    url.password ||
    url.origin !== value
  )
    throw new TypeError("Browser send rules require an exact HTTP(S) origin.");
  return url.origin;
}

function emptyState() {
  return { version: STATE_VERSION, businesses: {} };
}

function parseState(value) {
  if (
    !isRecord(value) ||
    value.version !== STATE_VERSION ||
    !isRecord(value.businesses)
  )
    throw new Error("Browser send-rule storage is invalid.");
  const entries = Object.entries(value.businesses);
  if (entries.length > MAX_BUSINESSES)
    throw new Error("Browser send-rule storage is invalid.");
  const businesses = {};
  for (const [rawBusinessId, rawOrigins] of entries) {
    const businessId = checkedBusinessId(rawBusinessId);
    if (
      !Array.isArray(rawOrigins) ||
      rawOrigins.length > MAX_ORIGINS_PER_BUSINESS
    )
      throw new Error("Browser send-rule storage is invalid.");
    const origins = rawOrigins.map((origin) =>
      normalizeBrowserSendRuleOrigin(origin),
    );
    if (new Set(origins).size !== origins.length)
      throw new Error("Browser send-rule storage is invalid.");
    businesses[businessId] = origins;
  }
  return { version: STATE_VERSION, businesses };
}

/** Main-process storage for person-approved, per-business browser send rules. */
export function createBrowserSendRuleStore(
  userDataPath,
  { platform = process.platform } = {},
) {
  if (!path.isAbsolute(userDataPath))
    throw new TypeError("Browser send-rule storage needs an absolute path.");
  const root = path.resolve(userDataPath);
  const file = path.join(root, "browser-send-rules.json");
  let state;
  let loading;
  let mutationTail = Promise.resolve();

  async function readState() {
    try {
      return parseState(JSON.parse(await readFile(file, "utf8")));
    } catch (error) {
      if (error && typeof error === "object" && error.code === "ENOENT")
        return emptyState();
      throw error;
    }
  }

  async function currentState() {
    if (state) return state;
    if (!loading) {
      loading = readState().then((value) => {
        state = value;
        return value;
      });
    }
    try {
      return await loading;
    } finally {
      loading = undefined;
    }
  }

  async function writeState(value) {
    const next = parseState(value);
    await mkdir(root, { recursive: true, mode: 0o700 });
    const temporary = `${file}.${randomUUID()}.tmp`;
    let handle;
    try {
      handle = await open(temporary, "wx", 0o600);
      await handle.writeFile(JSON.stringify(next));
      await handle.sync();
      await handle.close();
      handle = undefined;
      await rename(temporary, file);
      if (platform !== "win32") {
        const directory = await open(root, "r");
        try {
          await directory.sync();
        } finally {
          await directory.close();
        }
      }
      state = next;
    } catch (error) {
      await handle?.close().catch(() => {});
      await unlink(temporary).catch(() => {});
      throw error;
    }
  }

  function serialize(task) {
    const result = mutationTail.then(task);
    mutationTail = result.catch(() => undefined);
    return result;
  }

  function listFrom(value, businessId) {
    return [...(value.businesses[businessId] ?? [])];
  }

  return {
    async list(rawBusinessId) {
      const businessId = checkedBusinessId(rawBusinessId);
      return listFrom(await currentState(), businessId);
    },
    async has(rawBusinessId, rawOrigin) {
      const businessId = checkedBusinessId(rawBusinessId);
      const origin = normalizeBrowserSendRuleOrigin(rawOrigin);
      return (
        (await currentState()).businesses[businessId]?.includes(origin) === true
      );
    },
    add(rawBusinessId, rawOrigin) {
      const businessId = checkedBusinessId(rawBusinessId);
      const origin = normalizeBrowserSendRuleOrigin(rawOrigin);
      return serialize(async () => {
        const current = await currentState();
        const origins = listFrom(current, businessId);
        if (!origins.includes(origin)) {
          if (origins.length >= MAX_ORIGINS_PER_BUSINESS)
            throw new Error("This business has too many browser send rules.");
          const next = {
            version: STATE_VERSION,
            businesses: {
              ...current.businesses,
              [businessId]: [...origins, origin],
            },
          };
          await writeState(next);
          return [...next.businesses[businessId]];
        }
        return origins;
      });
    },
    remove(rawBusinessId, rawOrigin) {
      const businessId = checkedBusinessId(rawBusinessId);
      const origin = normalizeBrowserSendRuleOrigin(rawOrigin);
      return serialize(async () => {
        const current = await currentState();
        const origins = listFrom(current, businessId).filter(
          (entry) => entry !== origin,
        );
        if (origins.length === (current.businesses[businessId] ?? []).length)
          return origins;
        const businesses = { ...current.businesses };
        if (origins.length) businesses[businessId] = origins;
        else delete businesses[businessId];
        await writeState({ version: STATE_VERSION, businesses });
        return origins;
      });
    },
  };
}
