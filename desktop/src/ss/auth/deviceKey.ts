import { invokeTauri } from "@/shared/api/tauriTransport";

/**
 * This computer's device key.
 *
 * The key is the native host's identity key. The host creates it on the first launch, keeps it in the macOS Keychain
 * or the Windows Credential Manager (a 0600 file only where the build has no OS keyring) and loads the same key on
 * every later launch, so the renderer never creates, sees or stores a secret: it asks for the public half and has
 * the host sign. Nothing in this file touches a private key.
 */

/** Where the host keeps the key, as `get_identity` reports it. */
export type DeviceKeyStorage =
  | "system-keyring"
  | "local-file"
  | "environment"
  | "ephemeral";

export type DeviceKey = {
  /** 64 lower-case hex characters, the x-only public key the relay knows this computer by. */
  publicKey: string;
  storage: DeviceKeyStorage;
};

/** Why there is no usable device key. `message` is safe to show in a log, never carries a key. */
export class DeviceKeyError extends Error {
  readonly reason: "unavailable" | "needs_recovery" | "invalid";

  constructor(reason: DeviceKeyError["reason"], message: string) {
    super(message);
    this.name = "DeviceKeyError";
    this.reason = reason;
  }
}

type Invoke = <T>(
  command: string,
  args?: Record<string, unknown>,
) => Promise<T>;

type RawIdentity = {
  pubkey?: unknown;
  storage?: unknown;
  lost?: unknown;
  locked?: unknown;
  reset_failed?: unknown;
};

const HEX64 = /^[0-9a-f]{64}$/;
const HEX128 = /^[0-9a-f]{128}$/;
const STORAGES = new Set<string>([
  "system-keyring",
  "local-file",
  "environment",
  "ephemeral",
]);

/**
 * A device key source over the native host. The public key is read once and kept: the host holds one key for the
 * life of the process, so there is nothing to refresh, and every request asks for it.
 */
export function createDeviceKey(invoke: Invoke = invokeTauri) {
  let cached: Promise<DeviceKey> | null = null;

  async function load(): Promise<DeviceKey> {
    let raw: RawIdentity;
    try {
      raw = await invoke<RawIdentity>("get_identity");
    } catch {
      throw new DeviceKeyError(
        "unavailable",
        "The device key could not be read from the app.",
      );
    }
    // An ephemeral key (lost, locked or half-reset) is a throwaway the host made so the app can start. Registering it
    // would sign this computer in under a key that is gone at the next launch.
    if (
      raw.lost === true ||
      raw.locked === true ||
      raw.reset_failed === true ||
      raw.storage === "ephemeral"
    ) {
      throw new DeviceKeyError(
        "needs_recovery",
        "The device key is not stored on this computer.",
      );
    }
    const publicKey = typeof raw.pubkey === "string" ? raw.pubkey : "";
    if (!HEX64.test(publicKey) || !STORAGES.has(String(raw.storage))) {
      throw new DeviceKeyError(
        "invalid",
        "The app returned a device key in an unexpected form.",
      );
    }
    return { publicKey, storage: raw.storage as DeviceKeyStorage };
  }

  return {
    /** The device key's public half, read from the host on the first call and reused after that. */
    get(): Promise<DeviceKey> {
      if (!cached) {
        cached = load().catch((error) => {
          // A failure is not remembered: the next call asks again.
          cached = null;
          throw error;
        });
      }
      return cached;
    },
    /**
     * BIP-340 signature (128 hex characters) by the device key over `sha256("signalstory-auth:" + token)`, the proof
     * the relay checks before it registers this computer. Signed in the host; the token never leaves the call.
     */
    async signAuthToken(token: string): Promise<string> {
      const signature = await invoke<string>("ss_sign_auth_token", { token });
      if (typeof signature !== "string" || !HEX128.test(signature)) {
        throw new DeviceKeyError(
          "invalid",
          "The app returned a signature in an unexpected form.",
        );
      }
      return signature;
    },
  };
}

export type DeviceKeySource = ReturnType<typeof createDeviceKey>;

/** The app's one device key source. */
export const deviceKey: DeviceKeySource = createDeviceKey();
