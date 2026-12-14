import type { ProfilePatch, ProfileVm } from "../screens/Profile.vm.ts";
import { initialsOf, lastInText } from "./format.ts";
import type { DeviceRowData, MeData, MePatch } from "./types.ts";

/** The `notify` keys My profile keeps: for each notice, true when it also goes to WhatsApp. */
export const NOTICE_KEYS = {
  needsPerson: "needs_person_whatsapp",
  agentStops: "agent_or_connection_whatsapp",
  paymentRun: "payment_run_whatsapp",
} as const;

const flag = (notify: MeData["notify"], key: string, fallback: boolean) =>
  typeof notify[key] === "boolean" ? (notify[key] as boolean) : fallback;

/** My profile's model from the relay's answers. Pure: the clock is passed in. */
export function toProfileVm(
  me: MeData,
  devices: DeviceRowData[],
  now: Date,
  extra: { error?: string } = {},
): ProfileVm {
  return {
    initials: initialsOf(me.name),
    name: me.name,
    email: me.email,
    cell: me.cell ?? "",
    // The relay takes no photo, no change of email and no time for the daily summary in Phase 1.
    photoEditable: false,
    emailLocked: true,
    notices: {
      needsPerson: flag(me.notify, NOTICE_KEYS.needsPerson, true),
      agentStops: flag(me.notify, NOTICE_KEYS.agentStops, true),
      paymentRun: flag(me.notify, NOTICE_KEYS.paymentRun, false),
    },
    dailySummaryAt: "17:00",
    dailySummaryLocked: true,
    devices: devices.map((d) => ({
      id: d.pubkey,
      name: d.name,
      city: d.lastCity ?? "",
      lastUsed: lastInText(d.lastSeenAt, now),
      current: d.current,
    })),
    error: extra.error,
  };
}

/**
 * The body of `PATCH /api/ss/me` for a Save: name and cell as they are, and the notices as the WHOLE map (the relay replaces it
 * with what is sent), so notices this page does not own (such as the new-device one on People) are kept.
 */
export function toMePatch(me: MeData, patch: ProfilePatch): MePatch {
  const out: MePatch = {};
  if (patch.name !== undefined) out.name = patch.name;
  if (patch.cell !== undefined) out.cell = patch.cell;
  if (patch.notices) {
    const notify: Record<string, boolean> = {};
    for (const [key, value] of Object.entries(me.notify))
      if (typeof value === "boolean") notify[key] = value;
    for (const [name, value] of Object.entries(patch.notices))
      notify[NOTICE_KEYS[name as keyof typeof NOTICE_KEYS]] = value;
    out.notify = notify;
  }
  return out;
}
