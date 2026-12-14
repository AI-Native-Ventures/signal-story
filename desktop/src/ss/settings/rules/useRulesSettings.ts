// Rules and timers, wired to the relay (P6-T58): load what the relay holds, hand the screen a view model and the sections
// the relay can serve, and turn one Save press into the writes the relay takes.
//
// Where each field is written:
//   quiet, payment_fails, posts, free_previews   POST /api/ss/rules/settings/batch (P6-T55), one batch for each section, with
//                                                the version each value was read at
//   sending hours                                PUT /api/ss/sending (P2-T30: the relay's one writer for outreach.send_start
//                                                and outreach.send_end, which it keeps out of the batch)
//   new chats a day                              PUT /api/ss/sending/numbers/{id}, one for each number (it is a column of the
//                                                number, not a setting)
//
// One Save press is not one write. Each section is saved on its own, in board order, so a section that fails shows its
// message and the sections that went through stay saved (the brief asks for exactly this; the screen contract now says
// so). Within Sending the hours are one write and each number's cap is another (the relay has no batch that writes caps,
// and its settings batch refuses the sending window keys), so Sending can half-save: the saved part stays saved, the
// section stays unsaved with its error showing, and a later Save writes the rest. A failure is never swallowed: field
// errors reject as a `SettingsSaveError`, and a failure no field can show (a 500, a network error, a 422 entry for a key
// with no field) rejects with the field errors and that failure attached as `cause`, or on its own when no field failed.
import { t } from "@signal-story/i18n";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { SsApiError, type SsApi } from "../../api/client.ts";
import {
  type SettingsFieldErrors,
  SettingsSaveError,
} from "../../screens/settingsSave.ts";
import {
  type FieldWrite,
  type RelayRules,
  batchWrites,
  fieldOfKey,
  mountedSections,
  toVm,
} from "./mountSections.ts";
import type { RulesPatch, RulesTimersVm } from "./RulesTimersScreen.vm.ts";
import type { RulesSectionHook } from "./sections.ts";

/** The relay calls this screen makes. `SsApi` has them all; a test passes a fake with these five. */
export type RulesApi = Pick<
  SsApi,
  | "rulesSettings"
  | "saveRulesSettings"
  | "sending"
  | "saveSendingWindow"
  | "saveSendingNumberCap"
>;

export type RulesSettingsState =
  | { status: "loading" }
  | { status: "failed"; retry: () => void }
  | {
      status: "ready";
      vm: RulesTimersVm;
      /** The sections the relay can serve. Fixed once the page has loaded, so the screen's hooks run in one order. */
      sectionHooks: readonly RulesSectionHook[];
      onSave: (patch: RulesPatch) => Promise<void>;
    };

type Held = {
  settings: Map<string, { value: unknown; version: number }>;
  sending: NonNullable<RelayRules["sending"]> | null;
};

const record = (value: unknown): Record<string, unknown> | undefined =>
  typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;

async function load(api: RulesApi): Promise<Held> {
  const [list, sending] = await Promise.all([
    api.rulesSettings(),
    // A role that may not change sending rules is refused here (403): Sending is then absent, the rest stays.
    api.sending().catch((error) => {
      if (error instanceof SsApiError && error.status === 403) return null;
      throw error;
    }),
  ]);
  const settings = new Map<string, { value: unknown; version: number }>();
  for (const row of list.settings)
    settings.set(row.key, { value: row.value, version: row.version });
  return {
    settings,
    sending: sending && {
      windowStart: sending.windowStart,
      windowEnd: sending.windowEnd,
      numbers: sending.numbers.map((n) => ({
        id: n.id,
        cap: n.newChatsPerDay,
      })),
    },
  };
}

function isRefusal(error: unknown): error is SsApiError {
  return (
    error instanceof SsApiError && error.status >= 400 && error.status < 500
  );
}

/**
 * Saves one section's batch. Returns what the relay now holds for those keys, or the messages to show under its fields.
 * A 409 keeps what the person typed, moves the saved copy of the key that moved to the relay's value and says why.
 */
async function saveBatch(
  api: RulesApi,
  held: Held,
  writes: readonly FieldWrite[],
): Promise<{ errors?: SettingsFieldErrors }> {
  const errors: SettingsFieldErrors = {};
  const sendable: FieldWrite[] = [];
  // A field whose setting the relay does not list cannot be saved: it says so by name and the rest of the section goes.
  for (const write of writes) {
    if (held.settings.has(write.key)) sendable.push(write);
    else errors[write.field] = t("p6.rules.errors.notAvailable");
  }
  if (sendable.length === 0) return { errors };
  try {
    const saved = await api.saveRulesSettings(
      sendable.map((write) => ({
        key: write.key,
        value: write.value,
        expectedVersion: held.settings.get(write.key)?.version ?? 1,
      })),
    );
    for (const change of saved.changes)
      held.settings.set(change.key, {
        value: change.value,
        version: change.version,
      });
    return Object.keys(errors).length > 0 ? { errors } : {};
  } catch (error) {
    if (!isRefusal(error)) throw error;
    const body = error.body ?? {};
    if (error.status === 409 && typeof body.key === "string") {
      const field = fieldOfKey(body.key);
      if (typeof body.version === "number")
        held.settings.set(body.key, {
          value: body.value,
          version: body.version,
        });
      if (field) return { errors: { ...errors, [field]: error.message } };
    }
    if (error.status === 422 && Array.isArray(body.errors)) {
      let unmappable = 0;
      for (const one of body.errors) {
        const row = record(one);
        const field =
          typeof row?.key === "string" ? fieldOfKey(row.key) : undefined;
        if (field && typeof row?.message === "string")
          errors[field] = row.message;
        else unmappable += 1;
      }
      // An entry no field can show is not dropped just because another entry mapped: it rides
      // along as the cause, with the mapped messages still under their fields.
      if (unmappable > 0) {
        if (Object.keys(errors).length > 0)
          throw new SettingsSaveError(errors, "Settings not saved", error);
        throw error;
      }
      if (Object.keys(errors).length > 0) return { errors };
    }
    throw error;
  }
}

/** Saves the Sending section: the hours (one request), then the new chats a day for every number. */
async function saveSending(
  api: RulesApi,
  held: Held,
  changes: NonNullable<RulesPatch["sending"]>,
): Promise<{ errors?: SettingsFieldErrors }> {
  const sending = held.sending;
  if (!sending) return { errors: { start: t("p6.rules.errors.notAvailable") } };
  const errors: SettingsFieldErrors = {};
  if (changes.from !== undefined || changes.to !== undefined) {
    try {
      await api.saveSendingWindow({
        ...(changes.from !== undefined ? { windowStart: changes.from } : {}),
        ...(changes.to !== undefined ? { windowEnd: changes.to } : {}),
      });
      if (changes.from !== undefined) sending.windowStart = changes.from;
      if (changes.to !== undefined) sending.windowEnd = changes.to;
    } catch (error) {
      if (!isRefusal(error)) throw error;
      const key = error.body?.key;
      const field =
        key === "outreach.send_end" ||
        (changes.from === undefined && key === undefined)
          ? "end"
          : "start";
      errors[field] = error.message;
    }
  }
  if (changes.newChatsPerDay !== undefined) {
    if (sending.numbers.length === 0) {
      errors.newChatsPerDay = t("p6.rules.errors.noNumber");
    } else {
      for (const number of sending.numbers) {
        if (number.cap === changes.newChatsPerDay) continue;
        try {
          await api.saveSendingNumberCap(number.id, changes.newChatsPerDay);
          number.cap = changes.newChatsPerDay;
        } catch (error) {
          if (!isRefusal(error)) throw error;
          errors.newChatsPerDay = error.message;
          break;
        }
      }
    }
  }
  return Object.keys(errors).length > 0 ? { errors } : {};
}

/** Frame state the relay does not hold: the board's first-paint unsaved bar and the nav's needs count, when the caller has them. */
export type RulesSettingsOptions = { unsaved?: boolean; needsCount?: number };

/**
 * Loads Rules and timers and returns what the route draws. `api` must be stable (the app's one client): the load runs again
 * only for a new `api` or a retry.
 */
export function useRulesSettings(
  api: RulesApi,
  options?: RulesSettingsOptions,
): RulesSettingsState {
  const unsaved = options?.unsaved;
  const needsCount = options?.needsCount;
  const [attempt, setAttempt] = useState(0);
  const [loaded, setLoaded] = useState<
    | { status: "loading" }
    | { status: "failed" }
    | { status: "ready"; rules: RelayRules }
  >({ status: "loading" });
  const held = useRef<Held | null>(null);
  const hooks = useRef<readonly RulesSectionHook[] | null>(null);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `attempt` is the retry press
  useEffect(() => {
    let current = true;
    setLoaded({ status: "loading" });
    load(api).then(
      (next) => {
        if (!current) return;
        held.current = next;
        // The sections are chosen once per load, and kept for as long as the page is open.
        hooks.current = mountedSections(
          new Set(next.settings.keys()),
          next.sending !== null,
        ).hooks;
        setLoaded({ status: "ready", rules: next });
      },
      () => {
        if (current) setLoaded({ status: "failed" });
      },
    );
    return () => {
      current = false;
    };
  }, [api, attempt]);

  const retry = useCallback(() => setAttempt((n) => n + 1), []);

  const onSave = useCallback(
    async (patch: RulesPatch) => {
      const now = held.current;
      if (!now) throw new Error(t("p6.rules.errors.notLoaded"));
      const errors: SettingsFieldErrors = {};
      const unexplained: unknown[] = [];
      const run = async (
        job: () => Promise<{ errors?: SettingsFieldErrors }>,
      ) => {
        try {
          Object.assign(errors, (await job()).errors);
        } catch (error) {
          // A combined refusal keeps both halves: its field messages join the others, and the
          // failure none of them can show is kept for the cause below.
          if (error instanceof SettingsSaveError) {
            Object.assign(errors, error.fieldErrors);
            if (error.cause !== undefined) unexplained.push(error.cause);
          } else {
            unexplained.push(error);
          }
        }
      };
      // Board order: quiet, payment fails, posts, sending, free previews. Each section on its own.
      const sections = batchWrites(patch);
      const order = ["quiet", "paymentFails", "posts"] as const;
      const batchOf = (name: string) =>
        sections.find((s) => s[0]?.section === name);
      for (const name of order) {
        const writes = batchOf(name);
        if (writes) await run(() => saveBatch(api, now, writes));
      }
      if (patch.sending) {
        const sendingChanges = patch.sending;
        await run(() => saveSending(api, now, sendingChanges));
      }
      const previews = batchOf("freePreviews");
      if (previews) await run(() => saveBatch(api, now, previews));
      // The saved copy moves for every section that went through (and for a key that moved under a 409).
      setLoaded({
        status: "ready",
        rules: {
          settings: new Map(now.settings),
          sending: now.sending && {
            ...now.sending,
            numbers: now.sending.numbers.map((n) => ({ ...n })),
          },
        },
      });
      const cause =
        unexplained.length === 0
          ? undefined
          : unexplained.length === 1
            ? unexplained[0]
            : new AggregateError(
                unexplained,
                "Several sections could not be saved",
              );
      if (Object.keys(errors).length > 0)
        throw new SettingsSaveError(errors, "Settings not saved", cause);
      if (cause !== undefined) throw cause;
    },
    [api],
  );

  return useMemo((): RulesSettingsState => {
    if (loaded.status === "loading") return { status: "loading" };
    if (loaded.status === "failed") return { status: "failed", retry };
    return {
      status: "ready",
      vm: {
        ...toVm(loaded.rules),
        ...(unsaved !== undefined ? { unsaved } : {}),
        ...(needsCount !== undefined ? { needsCount } : {}),
      },
      sectionHooks: hooks.current ?? [],
      onSave,
    };
  }, [loaded, retry, onSave, unsaved, needsCount]);
}
