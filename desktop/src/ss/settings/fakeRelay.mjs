// An in-memory stand-in for the relay's People, Roles, My profile and Activity log routes, shaped as the relay answers
// (crates/buzz-relay/src/ss/*). Tests only: nothing here touches a network.
import { SsApiError } from "../api/client.ts";

export const NOW = new Date("2026-12-11T10:00:00Z");
export const ADA = "11111111-1111-1111-1111-111111111111";
export const THABO = "22222222-2222-2222-2222-222222222222";
export const NALEDI = "33333333-3333-3333-3333-333333333333";

export const ROLES = {
  permissions: [
    "see_home_pipeline_needs",
    "approve_daily_list",
    "check_previews_answer_chats",
    "approve_entrepreneurs",
    "see_revenue",
    "approve_payouts_refunds",
    "change_prices_commission",
    "change_agent_instructions",
    "connect_accounts_invite_admins",
  ],
  roles: [
    {
      role: "everything",
      allows: Object.fromEntries(
        [
          "see_home_pipeline_needs",
          "approve_daily_list",
          "check_previews_answer_chats",
          "approve_entrepreneurs",
          "see_revenue",
          "approve_payouts_refunds",
          "change_prices_commission",
          "change_agent_instructions",
          "connect_accounts_invite_admins",
        ].map((p) => [p, true]),
      ),
    },
    {
      role: "run_the_day",
      allows: {
        see_home_pipeline_needs: true,
        approve_daily_list: true,
        check_previews_answer_chats: true,
        approve_entrepreneurs: true,
        see_revenue: false,
        approve_payouts_refunds: false,
        change_prices_commission: false,
        change_agent_instructions: true,
        connect_accounts_invite_admins: false,
      },
    },
    {
      role: "see_money",
      allows: {
        see_home_pipeline_needs: false,
        approve_daily_list: false,
        check_previews_answer_chats: false,
        approve_entrepreneurs: false,
        see_revenue: true,
        approve_payouts_refunds: false,
        change_prices_commission: false,
        change_agent_instructions: false,
        connect_accounts_invite_admins: false,
      },
    },
  ],
};

export function fakeRelay(over = {}) {
  const state = {
    calls: [],
    admins: [
      {
        id: ADA,
        email: "ada@example.test",
        name: "Ada M.",
        cell: "+27 82 000 0001",
        photoMediaId: null,
        role: "everything",
        status: "active",
        notify: {},
        lastIn: { at: "2026-12-11T09:58:00Z", city: "Cape Town" },
      },
      {
        id: THABO,
        email: "thabo@example.test",
        name: "Thabo N.",
        cell: null,
        photoMediaId: null,
        role: "run_the_day",
        status: "active",
        notify: {},
        lastIn: { at: "2026-12-10T08:00:00Z", city: null },
      },
      {
        id: NALEDI,
        email: "naledi@example.test",
        name: "Naledi K.",
        cell: null,
        photoMediaId: null,
        role: "see_money",
        status: "active",
        notify: {},
        lastIn: null,
      },
    ],
    notify: {
      needs_person_whatsapp: true,
      agent_or_connection_whatsapp: true,
      payment_run_whatsapp: false,
    },
    name: "Ada M.",
    cell: "+27 82 000 0001",
    devices: [
      {
        pubkey: "dev-this",
        name: "Ada's MacBook Pro",
        platform: "macos",
        lastSeenAt: "2026-12-11T09:59:00Z",
        lastCity: "Cape Town",
        current: true,
      },
      {
        pubkey: "dev-other",
        name: "Office Windows PC",
        platform: "windows",
        lastSeenAt: "2026-12-10T12:00:00Z",
        lastCity: "Johannesburg",
        current: false,
      },
    ],
    log: [],
    standin: {
      id: "",
      name: "",
      send: true,
      schedule: true,
      afterMinutes: 120,
    },
    signedOut: false,
    settings: {},
    ...over,
  };
  let seq = 0;
  const addLog = (action, target, details = null) =>
    state.log.unshift({
      id: ++seq + 1000,
      at: "2026-12-11T09:30:00Z",
      actor: { kind: "person", id: ADA, owner_admin_id: null },
      action,
      target,
      details,
    });
  const guard = () => {
    if (state.signedOut)
      throw new SsApiError("device_signed_out", { status: 401 });
  };
  const me = () => ({
    id: ADA,
    email: "ada@example.test",
    name: state.name,
    cell: state.cell,
    photoMediaId: null,
    role: state.admins[0].role,
    status: "active",
    notify: state.notify,
    permissions: ROLES.permissions,
  });
  const api = {
    admins: async () => {
      guard();
      state.calls.push(["admins"]);
      return { admins: structuredClone(state.admins) };
    },
    changeRole: async (id, role) => {
      guard();
      state.calls.push(["changeRole", id, role]);
      const a = state.admins.find((x) => x.id === id);
      const from = a.role;
      a.role = role;
      addLog("admin.role_changed", { kind: "admin", id }, { from, to: role });
    },
    roles: async () => {
      guard();
      state.calls.push(["roles"]);
      return structuredClone(state.roles ?? ROLES);
    },
    me: async () => {
      guard();
      return me();
    },
    updateMe: async (patch) => {
      guard();
      state.calls.push(["updateMe", patch]);
      if (patch.name !== undefined) state.name = patch.name;
      if (patch.cell !== undefined) state.cell = patch.cell;
      if (patch.notify) state.notify = patch.notify;
      return me();
    },
    devices: async () => {
      guard();
      return { devices: structuredClone(state.devices) };
    },
    signOutDevice: async (pubkey) => {
      guard();
      state.calls.push(["signOutDevice", pubkey]);
      state.devices = state.devices.filter((d) => d.pubkey !== pubkey);
    },
    signOutEverywhere: async () => {
      guard();
      state.calls.push(["signOutEverywhere"]);
      state.signedOut = true;
    },
    activity: async (query) => {
      guard();
      state.calls.push(["activity", query]);
      if (state.activity) return state.activity(query);
      const rows = state.log.filter(
        (r) => !query.who || `${r.actor.kind}:${r.actor.id}` === query.who,
      );
      return { rows, next: null };
    },
    standin: async () => ({
      standIn: state.standin.id
        ? {
            id: state.standin.id,
            name: state.standin.name,
            role: "everything",
            canApprove: true,
          }
        : null,
      afterMinutes: state.standin.afterMinutes,
      dailyList: { deadlineMinute: 480, send: state.standin.send },
      posts: {
        deadlineDay: 0,
        deadlineMinute: 1080,
        schedule: state.standin.schedule,
      },
      moneyWaits: true,
    }),
    putSetting: async (key, value) => {
      guard();
      state.calls.push(["putSetting", key, value]);
      state.settings[key] = value;
      // The settings the People page writes are the ones `standin()` reads back, as on the relay.
      if (key === "people.stand_in_admin_id") {
        state.standin.id = value;
        state.standin.name =
          state.admins.find((a) => a.id === value)?.name ?? "";
      }
      if (key === "people.stand_in_after_minutes")
        state.standin.afterMinutes = value;
      if (key === "stand_in.daily_list_send") state.standin.send = value;
      if (key === "stand_in.posts_schedule") state.standin.schedule = value;
    },
    inviteAdmin: async (input) => {
      guard();
      state.calls.push(["inviteAdmin", input]);
    },
  };
  return {
    state,
    api,
    addLog,
    services: { api, onSignedOut: () => state.calls.push(["onSignedOut"]) },
  };
}
