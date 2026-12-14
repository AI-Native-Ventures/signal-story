import { useState } from "react";
import type { RulesSettingRow } from "../../api/client.ts";
import { RulesTimersRoute } from "./RulesTimersRoute.tsx";
import type { RulesTimersVm } from "./RulesTimersWiredScreen.vm.ts";
import type { RulesApi } from "./useRulesSettings.ts";

// admin/SettingsRules wired (P6-T58): the real route over a fake relay at the `RulesApi` seam, for the pixel check. The
// pure screen's registration (settings-rules.screens.ts) is replaced by this one, so the board is checked against what
// the relay path draws: mountSections deciding the five sections from the fake relay's list, the loading state passing,
// and every value read back through toVm. The fake holds the fixture's values (the board's numbers), with every key the
// five sections write listed, so all five sections mount. The `vm` the harness hands in only supplies the frame state
// the relay does not hold (first-paint unsaved bar, nav needs count); the drawn values come from the fake relay.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const SEEDED: ReadonlyArray<readonly [string, unknown]> = [
  ["outreach.ignored_hours", 72],
  ["calls.max_tries", 3],
  ["billing.retry_days", 3],
  ["billing.call_day", 7],
  ["billing.pause_day", 14],
  ["billing.takedown_day", 30],
  ["posts.post_on_day_default", true],
  ["posts.client_can_require_ok", true],
  ["preview.confirm_method", "both"],
  ["preview.per_contact", 1],
  ["preview.code_minutes", 10],
  ["preview.wrong_tries", 3],
  ["preview.per_device_per_day", 2],
];

const kindOf = (value: unknown): string =>
  typeof value === "boolean"
    ? "bool"
    : typeof value === "string"
      ? "text"
      : Array.isArray(value)
        ? "list"
        : "int";

/** A fake relay at the five calls the route makes, holding the seeded values above. Saves update what a reload reads. */
function createWiredApi(): RulesApi {
  const held = new Map(
    SEEDED.map(([key, value]) => [key, { value, version: 1 }]),
  );
  const numbers = [
    { id: "n1", newChatsPerDay: 30 },
    { id: "n2", newChatsPerDay: 30 },
  ];
  const window = { windowStart: "08:00", windowEnd: "18:00" };
  return {
    rulesSettings: async () => ({
      settings: [...held].map(
        ([key, row]): RulesSettingRow => ({
          key,
          value: row.value,
          version: row.version,
          default: row.value,
          kind: kindOf(row.value),
        }),
      ),
    }),
    saveRulesSettings: async (changes) => ({
      changes: changes.map((change) => {
        const row = held.get(change.key) ?? { value: change.value, version: 0 };
        row.value = change.value;
        row.version += 1;
        held.set(change.key, row);
        return { key: change.key, value: row.value, version: row.version };
      }),
    }),
    sending: async () => ({ numbers, ...window }),
    saveSendingWindow: async (next) => {
      if (next.windowStart !== undefined) window.windowStart = next.windowStart;
      if (next.windowEnd !== undefined) window.windowEnd = next.windowEnd;
    },
    saveSendingNumberCap: async (id, cap) => {
      const number = numbers.find((n) => n.id === id);
      if (number) number.newChatsPerDay = cap;
    },
  };
}

/** Settings, Rules and timers on the real route, over a fake relay (the pixel check's wired screen). */
export function RulesTimersWiredScreen({ vm }: { vm: RulesTimersVm }) {
  const [api] = useState(createWiredApi);
  return (
    <RulesTimersRoute
      api={api}
      unsaved={vm.unsaved}
      needsCount={vm.needsCount}
    />
  );
}
