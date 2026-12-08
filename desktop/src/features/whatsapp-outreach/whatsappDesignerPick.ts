/**
 * The designer a person picked last, remembered per community so the next lead starts on the
 * same agent. Only a convenience: a missing, blocked or unreadable store means no memory, never
 * an error.
 */

const KEY_PREFIX = "whatsapp-outreach-designer:v1:";
const PUBKEY = /^[0-9a-f]{64}$/iu;

function defaultStore(): Pick<Storage, "getItem" | "setItem"> | null {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

/** The designer last picked in this community, or `null`. */
export function readLastDesigner(
  communityId: string | null | undefined,
  store: Pick<Storage, "getItem"> | null = defaultStore(),
): string | null {
  if (!communityId || !store) return null;
  try {
    const value = store.getItem(`${KEY_PREFIX}${communityId}`);
    return value && PUBKEY.test(value) ? value.toLowerCase() : null;
  } catch {
    return null;
  }
}

/** Remembers the designer picked in this community. */
export function writeLastDesigner(
  communityId: string | null | undefined,
  designer: string,
  store: Pick<Storage, "setItem"> | null = defaultStore(),
): void {
  if (!communityId || !store || !PUBKEY.test(designer)) return;
  try {
    store.setItem(`${KEY_PREFIX}${communityId}`, designer.toLowerCase());
  } catch {
    // Storage can be full or blocked. The pick just is not remembered.
  }
}
