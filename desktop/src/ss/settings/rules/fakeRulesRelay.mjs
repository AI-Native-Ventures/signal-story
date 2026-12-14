// A fake relay for the Rules and timers wiring tests (P6-T58): the five routes the page calls, with the behaviour the real
// ones have (all-or-nothing batch, versions, 409 with the key that moved, 422 with one error for each bad key, one
// `setting.changed` row for each key that changed). It answers `fetch`, so the real typed client (`createSsApi`) runs
// against it. No network.
import { createSsApi } from "../../api/client.ts";

const STALE =
  "Someone else changed this setting. Review the new value and try again.";

/** The settings Phase 2 and 3 register on the relay today, as the real list shows them. */
export const BASE_SETTINGS = {
  "outreach.ignored_hours": { value: 72, min: 1, max: 720 },
  "calls.max_tries": { value: 3, min: 1, max: 10 },
  "notices.quiet_from": { value: "18:00" },
  "preview.confirm_method": { value: "both" },
  "preview.per_contact": { value: 1, min: 1, max: 10 },
  "preview.code_minutes": { value: 10, min: 1, max: 60 },
  "preview.wrong_tries": { value: 3, min: 1, max: 10 },
  "preview.per_device_per_day": { value: 2, min: 1, max: 20 },
};

/** The four Phase 4 payment keys and the two posts keys (P4-T17), for a relay that has merged them. */
export const PHASE_4_SETTINGS = {
  "billing.retry_days": { value: [1, 3, 7] },
  "billing.call_day": { value: 7, min: 1, max: 365 },
  "billing.pause_day": { value: 14, min: 1, max: 365 },
  "billing.takedown_day": { value: 30, min: 1, max: 365 },
  "posts.post_on_day_default": { value: true },
  "posts.client_can_require_ok": { value: true },
};

const json = (status, body) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });

export function startFakeRelay({
  settings = BASE_SETTINGS,
  numbers = [
    { id: "n1", newChatsPerDay: 30 },
    { id: "n2", newChatsPerDay: 30 },
  ],
  sending = true,
} = {}) {
  const held = new Map(
    Object.entries(settings).map(([key, row]) => [key, { ...row, version: 1 }]),
  );
  const relay = {
    /** One entry for every `setting.changed` row the relay wrote: { key, from, to }. */
    activity: [],
    /** Every request: "GET /path" or "POST /path" with its body. */
    requests: [],
    window: { windowStart: "08:00", windowEnd: "18:00" },
    numbers: numbers.map((n) => ({ ...n })),
    /** Make the next load fail (a 500) this many times. */
    failLoads: 0,
    /** The role may not change sending: GET /api/ss/sending answers 403. */
    sending,
    /** What another admin does between this admin's load and save. */
    otherAdminSets(key, value) {
      const row = held.get(key);
      relay.activity.push({ key, from: row.value, to: value });
      row.value = value;
      row.version += 1;
    },
    value: (key) => held.get(key)?.value,
    version: (key) => held.get(key)?.version,
    batches: 0,
    /** Answer this status (instead of saving) when a batch touches the key: `{ key: 500 }`. */
    batchStatusByKey: {},
    /** Refuse the cap write for a number this many times: `{ n2: 1 }`. */
    capRefusals: {},
    /** Extra entries appended to a 422 batch's errors (for an entry the page cannot map to a field). */
    extraBatchErrors: [],
  };

  const fetcher = async (url, init) => {
    const { pathname } = new URL(url);
    const method = init.method;
    const body = init.body ? JSON.parse(init.body) : undefined;
    relay.requests.push({ method, path: pathname, body });
    if (method === "GET" && pathname === "/api/ss/rules/settings") {
      if (relay.failLoads > 0) {
        relay.failLoads -= 1;
        return json(500, { error: "unavailable" });
      }
      return json(200, {
        settings: [...held].map(([key, row]) => ({
          key,
          value: row.value,
          version: row.version,
          default: row.value,
          kind: "int",
        })),
      });
    }
    if (method === "GET" && pathname === "/api/ss/sending") {
      if (!relay.sending)
        return json(403, { error: "not_allowed", message: "no" });
      return json(200, {
        numbers: relay.numbers,
        ...relay.window,
      });
    }
    if (method === "POST" && pathname === "/api/ss/rules/settings/batch") {
      relay.batches += 1;
      for (const change of body.changes) {
        const status = relay.batchStatusByKey[change.key];
        if (status)
          return json(status, {
            error: "unavailable",
            message: "The relay could not save that right now.",
          });
      }
      const errors = [];
      for (const change of body.changes) {
        const row = held.get(change.key);
        if (!row) {
          errors.push({
            key: change.key,
            code: "unknown_setting",
            message: "There is no setting with that name.",
          });
        } else if (
          typeof row.value === "number" &&
          (typeof change.value !== "number" ||
            change.value < row.min ||
            change.value > row.max)
        ) {
          errors.push({
            key: change.key,
            code: "out_of_range",
            message: `Use a value between ${row.min} and ${row.max}.`,
          });
        }
      }
      if (errors.length > 0)
        return json(422, {
          error: "invalid",
          message: "Some settings cannot be saved. Fix them and try again.",
          errors: [...errors, ...relay.extraBatchErrors],
        });
      for (const change of body.changes) {
        const row = held.get(change.key);
        if (row.version !== change.expectedVersion)
          return json(409, {
            error: "stale_version",
            message: STALE,
            key: change.key,
            version: row.version,
            value: row.value,
          });
      }
      const changes = [];
      for (const change of body.changes) {
        const row = held.get(change.key);
        relay.activity.push({
          key: change.key,
          from: row.value,
          to: change.value,
        });
        row.value = change.value;
        row.version += 1;
        changes.push({
          key: change.key,
          value: row.value,
          version: row.version,
        });
      }
      return json(200, { changes });
    }
    if (method === "PUT" && pathname === "/api/ss/sending") {
      const start = body.windowStart ?? relay.window.windowStart;
      const end = body.windowEnd ?? relay.window.windowEnd;
      if (start < "08:00" || end > "18:00")
        return json(422, {
          error: "out_of_range",
          message: "Sending may only start and stop between 08:00 and 18:00.",
          key: start < "08:00" ? "outreach.send_start" : "outreach.send_end",
        });
      if (start >= end)
        return json(422, {
          error: "window_order",
          message: "Sending must start before it stops.",
        });
      if (body.windowStart)
        relay.activity.push({
          key: "outreach.send_start",
          from: relay.window.windowStart,
          to: body.windowStart,
        });
      if (body.windowEnd)
        relay.activity.push({
          key: "outreach.send_end",
          from: relay.window.windowEnd,
          to: body.windowEnd,
        });
      relay.window = { windowStart: start, windowEnd: end };
      return json(200, {});
    }
    const number = pathname.match(/^\/api\/ss\/sending\/numbers\/([^/]+)$/);
    if (method === "PUT" && number) {
      const row = relay.numbers.find((n) => n.id === number[1]);
      if (!row) return json(404, { error: "not_found" });
      if (relay.capRefusals[row.id] > 0) {
        relay.capRefusals[row.id] -= 1;
        return json(422, {
          error: "out_of_range",
          message: "This number cannot be changed right now.",
        });
      }
      if (body.cap > 1000)
        return json(422, {
          error: "out_of_range",
          message: "New chats per day must be between 0 and 1000.",
        });
      relay.activity.push({
        key: `sending_number.${row.id}.cap`,
        from: row.newChatsPerDay,
        to: body.cap,
      });
      row.newChatsPerDay = body.cap;
      return json(200, {});
    }
    return json(404, { error: "not_found" });
  };

  const api = createSsApi({
    baseUrl: "http://127.0.0.1:1",
    sign: async () => ({ kind: 27235, id: "x", sig: "y" }),
    fetcher,
  });
  return { relay, api };
}
