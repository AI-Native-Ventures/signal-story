// Which sections of Rules and timers the relay can serve, and how each one's fields map to settings (P6-T58).
//
// The frame (RulesFrame.tsx) draws any list of sections. This file decides the list for a real relay: a section is mounted
// only when the relay lists every setting it writes (`GET /api/ss/rules/settings`) and, for Sending, answers
// `GET /api/ss/sending`. A section whose phase has not merged is simply absent, and the page still saves the others.
//
// The server side of the same list is `RulesRegistry::standard()` in crates/buzz-relay/src/ss/p6/rules_settings/registry.rs:
// a key is saved through the batch only when that registry allows it. Keep the two in step (a key here that the registry
// does not allow is refused with 422 `key_not_allowed`).
import {
  PAYMENT_FAILURE_KEYS,
  usePaymentFailureSection,
} from "../sections/PaymentFailureSection.tsx";
import {
  POSTS_POLICY_KEYS,
  usePostsPolicySection,
} from "../sections/PostsPolicySection.tsx";
import { useFreePreviewsSection } from "./FreePreviewsSection.tsx";
import { useQuietSection } from "./QuietSection.tsx";
import type {
  ConfirmMode,
  RulesPatch,
  RulesTimersVm,
} from "./RulesTimersScreen.vm.ts";
import { useSendingSection } from "./SendingSection.tsx";
import type { RulesSectionHook } from "./sections.ts";

/** The sections in board order. */
export const SECTION_ORDER = [
  "quiet",
  "payment_fails",
  "posts",
  "sending",
  "free_previews",
] as const;
export type SectionKey = (typeof SECTION_ORDER)[number];

const HOOKS: Record<SectionKey, RulesSectionHook> = {
  quiet: useQuietSection,
  payment_fails: usePaymentFailureSection,
  posts: usePostsPolicySection,
  sending: useSendingSection,
  free_previews: useFreePreviewsSection,
};

/** The setting each batch-saved field is written to, by the patch section it belongs to. */
export const SETTING_KEYS = {
  quiet: { quietHours: "outreach.ignored_hours", callTries: "calls.max_tries" },
  paymentFails: PAYMENT_FAILURE_KEYS,
  posts: POSTS_POLICY_KEYS,
  freePreviews: {
    confirm: "preview.confirm_method",
    perContact: "preview.per_contact",
    codeMinutes: "preview.code_minutes",
    wrongTries: "preview.wrong_tries",
    perDevicePerDay: "preview.per_device_per_day",
  },
} as const;

type PatchSection = keyof typeof SETTING_KEYS;

/** The patch section a screen section writes through the batch. Sending is not here: its hours and caps have their own routes. */
const PATCH_SECTION: Partial<Record<SectionKey, PatchSection>> = {
  quiet: "quiet",
  payment_fails: "paymentFails",
  posts: "posts",
  free_previews: "freePreviews",
};

/**
 * The sections to mount. `listed` is every key the relay listed; `sending` is whether the sending view answered. A section
 * needs all the keys it writes, except the fields that have no key at all (`realEmailsOnly`, which the board draws and the relay has no setting for).
 */
export function mountedSections(
  listed: ReadonlySet<string>,
  sending: boolean,
): { keys: SectionKey[]; hooks: RulesSectionHook[] } {
  const keys = SECTION_ORDER.filter((section) => {
    if (section === "sending") return sending;
    const patchSection = PATCH_SECTION[section];
    if (!patchSection) return false;
    return Object.values(SETTING_KEYS[patchSection]).every((key) =>
      listed.has(key),
    );
  });
  return { keys, hooks: keys.map((key) => HOOKS[key]) };
}

/** The relay's wire value for a field, and back. Most fields are the same on both sides. */
const WIRE = {
  /** The screen says "whatsapp", the relay says "whatsapp_only". */
  confirm: {
    toWire: (value: unknown) =>
      value === "whatsapp" ? "whatsapp_only" : value,
    fromWire: (value: unknown): ConfirmMode =>
      value === "whatsapp_only" ? "whatsapp" : "both",
  },
} as const;

export function toWire(field: string, value: unknown): unknown {
  return field === "confirm" ? WIRE.confirm.toWire(value) : value;
}

/** One batch-saved field of a patch: which section, which field, which setting and the value to write. */
export type FieldWrite = {
  section: PatchSection;
  field: string;
  key: string;
  value: unknown;
};

/** What the patch writes through the batch, one list per screen section (so each section saves on its own). */
export function batchWrites(patch: RulesPatch): FieldWrite[][] {
  const out: FieldWrite[][] = [];
  for (const section of Object.keys(SETTING_KEYS) as PatchSection[]) {
    const changes = (patch as Record<string, Record<string, unknown>>)[section];
    if (!changes) continue;
    const keys = SETTING_KEYS[section] as Record<string, string>;
    const writes: FieldWrite[] = [];
    for (const [field, value] of Object.entries(changes)) {
      if (value === undefined) continue;
      // A field with no setting is written to a key that is never listed: the caller refuses it by name.
      writes.push({
        section,
        field,
        key: keys[field] ?? `${section}.${field}`,
        value: toWire(field, value),
      });
    }
    if (writes.length > 0) out.push(writes);
  }
  return out;
}

/** The field a setting key is shown under, in the sections' own words (for the message under a field). */
export function fieldOfKey(key: string): string | undefined {
  for (const keys of Object.values(SETTING_KEYS)) {
    for (const [field, k] of Object.entries(keys)) {
      if (k === key) return field;
    }
  }
  return undefined;
}

/** What the relay holds, as the screen needs it. */
export type RelayRules = {
  /** Every listed setting with its value and version. */
  settings: ReadonlyMap<string, { value: unknown; version: number }>;
  /** The sending view, or `null` when the relay did not answer it for this role. */
  sending: {
    windowStart: string;
    windowEnd: string;
    numbers: { id: string; cap: number }[];
  } | null;
};

const num = (rules: RelayRules, key: string, fallback: number) => {
  const value = rules.settings.get(key)?.value;
  return typeof value === "number" ? value : fallback;
};
const flag = (rules: RelayRules, key: string, fallback: boolean) => {
  const value = rules.settings.get(key)?.value;
  return typeof value === "boolean" ? value : fallback;
};

/**
 * The view model from what the relay holds. A section that is not mounted still gets values (the frame never draws them),
 * so the model stays whole. The new chats a day is one number on the screen and one cap for each sending number on the relay:
 * when every cap is the same that number is shown; when they differ the lowest cap is shown with `capsDiffer`, so the page
 * never presents one number's cap, or a half-saved set of caps, as the saved value for all of them. A Save writes the shown
 * value to every number.
 */
export function toVm(rules: RelayRules): RulesTimersVm {
  const retry = rules.settings.get(PAYMENT_FAILURE_KEYS.retryDays)?.value;
  const caps = rules.sending?.numbers.map((n) => n.cap) ?? [];
  const capsDiffer = caps.length > 0 && caps.some((cap) => cap !== caps[0]);
  return {
    quiet: {
      quietHours: num(rules, SETTING_KEYS.quiet.quietHours, 72),
      callTries: num(rules, SETTING_KEYS.quiet.callTries, 3),
    },
    paymentFails: {
      retryDays:
        Array.isArray(retry) && retry.every((d) => typeof d === "number")
          ? (retry as number[])
          : typeof retry === "number"
            ? retry
            : 3,
      callDays: num(rules, PAYMENT_FAILURE_KEYS.callDays, 7),
      pauseDays: num(rules, PAYMENT_FAILURE_KEYS.pauseDays, 14),
      downDays: num(rules, PAYMENT_FAILURE_KEYS.downDays, 30),
    },
    posts: {
      postOnTheDay: flag(rules, POSTS_POLICY_KEYS.postOnTheDay, true),
      clientsCanApproveFirst: flag(
        rules,
        POSTS_POLICY_KEYS.clientsCanApproveFirst,
        true,
      ),
    },
    sending: {
      newChatsPerDay: caps.length > 0 ? Math.min(...caps) : 0,
      ...(capsDiffer ? { capsDiffer: true } : {}),
      from: rules.sending?.windowStart ?? "08:00",
      to: rules.sending?.windowEnd ?? "18:00",
    },
    freePreviews: {
      confirm: WIRE.confirm.fromWire(
        rules.settings.get(SETTING_KEYS.freePreviews.confirm)?.value,
      ),
      perContact: num(rules, SETTING_KEYS.freePreviews.perContact, 1),
      codeMinutes: num(rules, SETTING_KEYS.freePreviews.codeMinutes, 10),
      wrongTries: num(rules, SETTING_KEYS.freePreviews.wrongTries, 3),
      perDevicePerDay: num(rules, SETTING_KEYS.freePreviews.perDevicePerDay, 2),
      // No setting holds this yet (see `mountedSections`): the switch shows the board's value and cannot be saved.
      realEmailsOnly: true,
    },
  };
}
