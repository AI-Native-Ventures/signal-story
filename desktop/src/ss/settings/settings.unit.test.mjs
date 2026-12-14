// P1-T13: the Settings words and wiring that need no DOM: times in Africa/Johannesburg, the Settings list's links, and the
// body a profile Save sends.
import assert from "node:assert/strict";
import test from "node:test";
import { initialsOf, lastInText, minuteText, whenText } from "./format.ts";
import { toMePatch } from "./profileVm.ts";
import { didText, fromOf, onText, namesOf } from "./activityVm.ts";
import { toPeopleVm } from "./peopleVm.ts";
import { toRolesVm } from "./rolesVm.ts";
import {
  BUILT_SETTINGS,
  SETTINGS_PATHS,
  isHeldSetting,
  settingsItemAt,
  settingsRouting,
} from "./SettingsLayout.tsx";

// 10:00 UTC is 12:00 in Johannesburg on 11 December 2026.
const NOW = new Date("2026-12-11T10:00:00Z");

test("a time is worded in Johannesburg time with Today and Yesterday", () => {
  assert.equal(whenText("2026-12-11T07:41:00Z", NOW), "Today 09:41");
  assert.equal(whenText("2026-12-10T14:20:00Z", NOW), "Yesterday 16:20");
  assert.equal(whenText("2026-12-05T12:12:00Z", NOW), "5 Dec 14:12");
  assert.equal(whenText("2025-12-05T12:12:00Z", NOW), "5 Dec 2025 14:12");
  // 22:30 UTC on the 10th is already the 11th in Johannesburg.
  assert.equal(whenText("2026-12-10T22:30:00Z", NOW), "Today 00:30");
});

test("last in says Now, Today, Yesterday or the date, and Not yet for nobody", () => {
  assert.equal(lastInText("2026-12-11T09:58:00Z", NOW), "Now");
  assert.equal(lastInText("2026-12-11T06:00:00Z", NOW), "Today");
  assert.equal(lastInText("2026-12-10T08:00:00Z", NOW), "Yesterday");
  assert.equal(lastInText("2026-12-01T08:00:00Z", NOW), "1 December");
  assert.equal(lastInText(null, NOW), "Not yet");
});

test("a future or broken last-in time is worded, never an exception or Today", () => {
  // Tomorrow in Johannesburg is a date, not Today.
  assert.equal(lastInText("2026-12-12T08:00:00Z", NOW), "12 December");
  // A broken stamp words as empty, so one bad row cannot stop the page drawing.
  assert.equal(lastInText("not a date", NOW), "");
  assert.equal(whenText("not a date", NOW), "");
});

const names = namesOf("me", [
  { id: "me", name: "Ada M." },
  { id: "other", name: "Thabo N." },
]);
const row = (action, kind, id, details = null) => ({
  id: 1,
  at: "2026-12-11T08:00:00Z",
  actor: { kind: "person", id: "other", owner_admin_id: null },
  action,
  target: { kind, id },
  details,
});

test("an action with no words falls back to Made a change, never the raw code", () => {
  assert.equal(didText("mystery.happened"), "Made a change");
  assert.equal(didText("admin.signed_in"), "Signed in");
});

test("the On column words a setting, a computer and an account, never their ids", () => {
  assert.equal(
    onText(
      row("setting.changed", "setting", "people.stand_in_admin_id"),
      names,
    ),
    "The stand-in for approvals",
  );
  assert.equal(
    onText(row("setting.changed", "setting", "some.unworded_key"), names),
    "A setting",
  );
  assert.equal(
    onText(
      row(
        "computer.linked",
        "computer",
        "d3d3d3d3-0000-4000-8000-000000000000",
        {
          name: "Studio Mac",
        },
      ),
      names,
    ),
    "Studio Mac",
  );
  assert.equal(
    onText(
      row(
        "computer.renamed",
        "computer",
        "d3d3d3d3-0000-4000-8000-000000000000",
      ),
      names,
    ),
    "A computer",
  );
  assert.equal(
    onText(
      row("connection.connected", "connection", "whatsapp_business"),
      names,
    ),
    "WhatsApp Business",
  );
  assert.equal(
    onText(row("agents.home_set", "agent", "designer"), names),
    "Designer",
  );
});

test("the stand-in options carry the wait and leave out who cannot approve", () => {
  const admin = (id, role) => ({
    id,
    email: `${id}@example.test`,
    name: id,
    cell: null,
    photoMediaId: null,
    role,
    status: "active",
    notify: {},
    lastIn: null,
  });
  const vm = toPeopleVm(
    {
      admins: [
        admin("ada", "everything"),
        admin("thabo", "run_the_day"),
        admin("naledi", "see_money"),
      ],
      standin: {
        standIn: {
          id: "thabo",
          name: "thabo",
          role: "run_the_day",
          canApprove: true,
        },
        afterMinutes: 90,
        dailyList: { deadlineMinute: 480, send: true },
        posts: { deadlineDay: 0, deadlineMinute: 1200, schedule: true },
        moneyWaits: true,
      },
      me: admin("ada", "everything"),
    },
    NOW,
  );
  assert.deepEqual(
    vm.standIn.options.map((o) => o.id),
    ["ada", "thabo"],
  );
  assert.equal(vm.standIn.afterMinutes, 90);
  assert.equal(vm.standIn.canApprove, true);
  assert.equal(vm.moneyWaits, true);
});

test("a role or permission with no words is left out of the matrix, never shown raw", () => {
  const vm = toRolesVm({
    permissions: ["fly_to_moon", "approve_daily_list"],
    roles: [
      { role: "superuser", allows: { fly_to_moon: true } },
      { role: "everything", allows: { approve_daily_list: true } },
    ],
  });
  assert.deepEqual(
    vm.roles.map((r) => r.id),
    ["everything"],
  );
  assert.deepEqual(
    vm.permissions.map((p) => p.id),
    ["approve_daily_list"],
  );
});

test("initials and minutes", () => {
  assert.equal(initialsOf("Ada M."), "AM");
  assert.equal(initialsOf("Naledi"), "N");
  assert.equal(initialsOf("Thabo van der Merwe"), "TM");
  assert.equal(minuteText(480), "08:00");
  assert.equal(minuteText(1085), "18:05");
});

test("the when filter becomes a from instant, and all time has none", () => {
  assert.equal(fromOf("7", NOW), "2026-12-04T10:00:00.000Z");
  assert.equal(fromOf("all", NOW), undefined);
});

test("every Settings item has an address, built items are not held and the rest are", () => {
  assert.equal(Object.keys(SETTINGS_PATHS).length, 15);
  for (const id of ["people", "log", "computer", "profile"])
    assert.equal(isHeldSetting(id), false);
  for (const id of ["plans", "pay", "biz", "connections"])
    assert.equal(isHeldSetting(id), true);
  assert.deepEqual([...BUILT_SETTINGS].sort(), [
    "computer",
    "log",
    "people",
    "profile",
  ]);
  assert.equal(settingsItemAt("/settings/people"), "people");
  assert.equal(settingsItemAt("/settings/people/"), "people");
  assert.equal(settingsItemAt("/settings/activity"), "log");
  assert.equal(settingsItemAt("/settings/nothing"), null);
});

test("on a canary build held items open; on any other they are switched off", () => {
  const opened = [];
  const canary = settingsRouting(true, (p) => opened.push(p));
  assert.deepEqual(canary.disabled, []);
  const live = settingsRouting(false, () => {});
  assert.ok(live.disabled.includes("plans"));
  assert.ok(!live.disabled.includes("people"));
  assert.equal(live.href("log"), "#/settings/activity");
  let prevented = 0;
  canary.onNavigate("pay", { preventDefault: () => (prevented += 1) });
  assert.deepEqual(opened, ["/settings/pay"]);
  assert.equal(prevented, 1);
});

test("a profile Save sends the whole notify map and keeps notices My profile does not own", () => {
  const me = {
    notify: {
      needs_person_whatsapp: true,
      new_device_signs_in: false,
      junk: "x",
    },
  };
  assert.deepEqual(
    toMePatch(me, { name: "Ada", notices: { paymentRun: true } }),
    {
      name: "Ada",
      notify: {
        needs_person_whatsapp: true,
        new_device_signs_in: false,
        payment_run_whatsapp: true,
      },
    },
  );
  assert.deepEqual(toMePatch(me, {}), {});
});
