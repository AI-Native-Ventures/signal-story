// P1-T13: People and access, What each role can do, My profile and the Activity log in a DOM (jsdom + @testing-library/react),
// connected to a fake relay. The boards are checked pixel for pixel by `pnpm -C desktop test:screens`; these tests click.
// Every test fails when the wiring it names is removed. Nothing here touches a network, a disk or the operating system.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { ADA, NOW, THABO, fakeRelay } from "./fakeRelay.mjs";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  // A loaded machine (the type check, other suites) can take longer than a second to draw the first page.
  rtl.configure({ asyncUtilTimeout: 15000 });
  const { SettingsServicesProvider } = await import("./SettingsServices.tsx");
  const { PeoplePage } = await import("./PeoplePage.tsx");
  const { RolesPage } = await import("./RolesPage.tsx");
  const { ProfilePage } = await import("./ProfilePage.tsx");
  const { ActivityLogPage } = await import("./ActivityLogPage.tsx");
  return {
    createElement,
    ...rtl,
    SettingsServicesProvider,
    PeoplePage,
    RolesPage,
    ProfilePage,
    ActivityLogPage,
  };
}

const now = () => NOW;
const mount = (t, relay, page, props = {}) =>
  t.render(
    t.createElement(
      t.SettingsServicesProvider,
      { value: relay.services },
      t.createElement(page, { now, ...props }),
    ),
  );

// ---------- people ----------

test("people_changing_a_role_shows_in_the_list_and_in_the_activity_log", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findAllByText("Thabo N.");
  t.fireEvent.click(
    t.screen.getByRole("button", { name: /Change\s*Thabo N\./ }),
  );
  const group = t.screen.getByRole("group", { name: "Role of Thabo N." });
  t.fireEvent.click(t.within(group).getByText("See money only"));
  await t.waitFor(() =>
    assert.deepEqual(
      relay.state.calls.find((c) => c[0] === "changeRole"),
      ["changeRole", THABO, "see_money"],
    ),
  );
  // The list is read again from the relay: Thabo now carries the new role.
  await t.waitFor(() =>
    assert.equal(relay.state.calls.filter((c) => c[0] === "admins").length, 2),
  );
  await t.waitFor(() =>
    assert.equal(t.screen.getAllByText("See money only").length, 2),
  );
  t.cleanup();
  // The activity log (same fake relay) says who did what.
  mount(t, relay, t.ActivityLogPage);
  await t.screen.findByText(
    "Thabo N., Run the day, not money to See money only",
  );
  assert.ok(t.screen.getByText("Changed a role"));
});

test("people_a_refused_role_change_says_so_and_changes_nothing", async () => {
  const t = await tools();
  const relay = fakeRelay();
  const { SsApiError } = await import("../api/client.ts");
  relay.api.changeRole = async () => {
    throw new SsApiError("last_everything_admin", { status: 409 });
  };
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findAllByText("Ada M.");
  t.fireEvent.click(t.screen.getByRole("button", { name: /Change\s*Ada M\./ }));
  t.fireEvent.click(
    t
      .within(t.screen.getByRole("group", { name: "Role of Ada M." }))
      .getByText("See money only"),
  );
  await t.screen.findByText(
    "There must always be one admin with the Everything role.",
  );
});

test("people_what_each_role_can_do_opens_the_roles_page", async () => {
  const t = await tools();
  const relay = fakeRelay();
  let opened = 0;
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => (opened += 1) });
  await t.screen.findAllByText("Ada M.");
  t.fireEvent.click(
    t.screen.getByRole("link", { name: "What each role can do" }),
  );
  assert.equal(opened, 1);
});

test("people_stand_in_changes_are_saved_with_the_unsaved_bar_as_their_own_settings", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findAllByText("Ada M.");
  const group = t.screen.getByRole("group", { name: "Stand-in for approvals" });
  t.fireEvent.click(t.within(group).getByText("Thabo N."));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Hold it" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await t.waitFor(() =>
    assert.ok(relay.state.calls.some((c) => c[0] === "putSetting")),
  );
  assert.deepEqual(
    relay.state.calls.filter((c) => c[0] === "putSetting"),
    [
      ["putSetting", "people.stand_in_admin_id", THABO],
      ["putSetting", "people.stand_in_after_minutes", 120],
      ["putSetting", "stand_in.daily_list_send", false],
    ],
  );
});

test("people_the_stand_in_choices_leave_out_an_admin_who_cannot_approve", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findAllByText("Ada M.");
  const group = t.screen.getByRole("group", { name: "Stand-in for approvals" });
  // Naledi K. is See money only: she cannot stand in, so she is not offered.
  assert.equal(t.within(group).queryByText("Naledi K."), null);
  assert.ok(t.within(group).getByText("Thabo N."));
  assert.ok(t.within(group).getByText("Nobody"));
});

test("people_a_partial_stand_in_save_stops_reloads_and_keeps_the_relays_words", async () => {
  const t = await tools();
  const relay = fakeRelay();
  const { SsApiError } = await import("../api/client.ts");
  const putSetting = relay.api.putSetting;
  relay.api.putSetting = async (key, value) => {
    if (key === "stand_in.daily_list_send")
      throw new SsApiError("invalid_value", {
        status: 422,
        message: "That daily list rule was refused.",
      });
    return putSetting(key, value);
  };
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findAllByText("Ada M.");
  const group = t.screen.getByRole("group", { name: "Stand-in for approvals" });
  t.fireEvent.click(t.within(group).getByText("Thabo N."));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Hold it" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Hold them" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  // The relay's refusal is shown, in its own words.
  await t.screen.findByText("That daily list rule was refused.");
  // The batch stopped at the refused setting: the posts rule was never sent.
  assert.deepEqual(
    relay.state.calls.filter((c) => c[0] === "putSetting").map((c) => c[1]),
    ["people.stand_in_admin_id", "people.stand_in_after_minutes"],
  );
  // The page re-read the relay after the refusal, so what was saved shows as saved.
  assert.ok(relay.state.calls.filter((c) => c[0] === "admins").length >= 2);
  await t.waitFor(() =>
    assert.equal(
      t.screen
        .getByRole("button", { name: "Thabo N." })
        .getAttribute("aria-pressed"),
      "true",
    ),
  );
});

test("people_without_the_everything_role_shows_a_clear_no_retry_state", async () => {
  const t = await tools();
  const relay = fakeRelay();
  const { SsApiError } = await import("../api/client.ts");
  relay.api.admins = async () => {
    throw new SsApiError("not_allowed", { status: 403 });
  };
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findByText(
    "Only an admin with the Everything role can see the people list.",
  );
  // A 403 does not heal by retrying: no Try again button is offered.
  assert.equal(t.screen.queryByRole("button", { name: "Try again" }), null);
});

test("people_invite_refusals_land_on_the_field_the_relay_names", async () => {
  const t = await tools();
  const relay = fakeRelay();
  const { SsApiError } = await import("../api/client.ts");
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findAllByText("Ada M.");
  const invite = async () => {
    t.fireEvent.click(
      t.screen.getByRole("button", { name: "Invite a person" }),
    );
    await t.screen.findByLabelText("Work email");
    t.fireEvent.change(t.screen.getByLabelText("Name"), {
      target: { value: "Zinhle P." },
    });
    t.fireEvent.change(t.screen.getByLabelText("Work email"), {
      target: { value: "zinhle@example.test" },
    });
    t.fireEvent.click(
      t.screen.getByRole("button", { name: "Send the invite" }),
    );
  };
  relay.api.inviteAdmin = async () => {
    throw new SsApiError("too_soon", { status: 429, message: "slow down" });
  };
  await invite();
  await t.screen.findByText(
    "Wait a little before sending another invite to that address.",
  );
  t.fireEvent.click(t.screen.getByRole("link", { name: "Cancel" }));
  relay.api.inviteAdmin = async () => {
    throw new SsApiError("invalid_field", {
      status: 422,
      message: "Use a name of 1 to 100 characters.",
    });
  };
  await invite();
  await t.screen.findByText("Use a name of 1 to 100 characters.");
});

test("people_a_signed_out_computer_is_told_once_not_on_every_render", async () => {
  const t = await tools();
  const relay = fakeRelay({ signedOut: true });
  const view = mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.waitFor(() =>
    assert.ok(relay.state.calls.some((c) => c[0] === "onSignedOut")),
  );
  view.rerender(
    t.createElement(
      t.SettingsServicesProvider,
      { value: relay.services },
      t.createElement(t.PeoplePage, { now, onOpenRoles: () => {} }),
    ),
  );
  view.rerender(
    t.createElement(
      t.SettingsServicesProvider,
      { value: relay.services },
      t.createElement(t.PeoplePage, { now, onOpenRoles: () => {} }),
    ),
  );
  await new Promise((r) => setImmediate(r));
  assert.equal(
    relay.state.calls.filter((c) => c[0] === "onSignedOut").length,
    1,
  );
});

test("people_the_new_device_notice_keeps_the_notices_my_profile_owns", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findAllByText("Ada M.");
  t.fireEvent.click(
    t.screen.getByRole("switch", {
      name: "Tell me when a new device signs in",
    }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await t.waitFor(() =>
    assert.ok(relay.state.calls.some((c) => c[0] === "updateMe")),
  );
  const [, patch] = relay.state.calls.find((c) => c[0] === "updateMe");
  // The relay replaces the whole map, so the other notices travel with it.
  assert.deepEqual(patch, {
    notify: {
      needs_person_whatsapp: true,
      agent_or_connection_whatsapp: true,
      payment_run_whatsapp: false,
      new_device_signs_in: false,
    },
  });
});

test("people_invite_a_person_posts_the_invite_and_reads_the_list_again", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.screen.findAllByText("Ada M.");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Invite a person" }));
  await t.screen.findByLabelText("Work email");
  t.fireEvent.change(t.screen.getByLabelText("Name"), {
    target: { value: "Zinhle P." },
  });
  t.fireEvent.change(t.screen.getByLabelText("Work email"), {
    target: { value: "zinhle@example.test" },
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Send the invite" }));
  await t.waitFor(() =>
    assert.ok(relay.state.calls.some((c) => c[0] === "inviteAdmin")),
  );
  const [, input] = relay.state.calls.find((c) => c[0] === "inviteAdmin");
  assert.equal(input.email, "zinhle@example.test");
  assert.equal(input.name, "Zinhle P.");
  await t.screen.findAllByText("Thabo N.");
});

test("people_a_signed_out_computer_goes_back_to_sign_in", async () => {
  const t = await tools();
  const relay = fakeRelay({ signedOut: true });
  mount(t, relay, t.PeoplePage, { onOpenRoles: () => {} });
  await t.waitFor(() =>
    assert.ok(relay.state.calls.some((c) => c[0] === "onSignedOut")),
  );
});

// ---------- roles ----------

test("roles_draws_the_matrix_the_relay_serves_not_a_hardcoded_one", async () => {
  const t = await tools();
  const relay = fakeRelay();
  // The relay says See money only may also approve the daily list: the page must show it.
  relay.state.roles = structuredClone((await import("./fakeRelay.mjs")).ROLES);
  relay.state.roles.roles[2].allows.approve_daily_list = true;
  mount(t, relay, t.RolesPage, { onBack: () => {} });
  const row = (
    await t.screen.findByText("Approve the daily list of offers")
  ).closest("tr");
  const cells = [...row.querySelectorAll("td")].slice(1);
  // Everything, Run the day, See money only: yes, yes, yes (served), not the three the unchanged matrix would give.
  assert.deepEqual(
    cells.map(
      (c) => c.querySelector('[role="img"][aria-label="Yes"]') !== null,
    ),
    [true, true, true],
  );
  const other = (
    await t.screen.findByText("See Revenue, payouts and invoices")
  ).closest("tr");
  assert.deepEqual(
    [...other.querySelectorAll("td")]
      .slice(1)
      .map((c) => c.querySelector('[role="img"][aria-label="Yes"]') !== null),
    [true, false, true],
  );
});

test("roles_a_role_or_permission_with_no_words_is_left_out_not_shown_raw", async () => {
  const t = await tools();
  const relay = fakeRelay();
  // The relay's own matrix, plus a role and a permission the app has no words for.
  const base = (await import("./fakeRelay.mjs")).ROLES;
  relay.state.roles = {
    permissions: ["fly_to_moon", ...base.permissions],
    roles: [
      { role: "superuser", allows: { fly_to_moon: true } },
      ...structuredClone(base.roles),
    ],
  };
  mount(t, relay, t.RolesPage, { onBack: () => {} });
  await t.screen.findByText("Approve the daily list of offers");
  assert.equal(t.screen.queryByText("superuser"), null);
  assert.equal(t.screen.queryByText("fly_to_moon"), null);
  assert.equal(
    t.screen.getByText("Everything", { selector: "th" }) !== null,
    true,
  );
});

test("roles_back_to_people_calls_back", async () => {
  const t = await tools();
  let back = 0;
  mount(t, fakeRelay(), t.RolesPage, { onBack: () => (back += 1) });
  t.fireEvent.click(
    await t.screen.findByRole("link", { name: "Back to people" }),
  );
  assert.equal(back, 1);
});

// ---------- profile ----------

test("profile_sign_out_on_another_device_removes_its_row", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.ProfilePage);
  await t.screen.findAllByText("Office Windows PC");
  t.fireEvent.click(
    t.screen.getByRole("button", { name: /Sign out\s*Office Windows PC/ }),
  );
  await t.waitFor(() =>
    assert.equal(t.screen.queryByText("Office Windows PC"), null),
  );
  assert.deepEqual(
    relay.state.calls.find((c) => c[0] === "signOutDevice"),
    ["signOutDevice", "dev-other"],
  );
  assert.ok(t.screen.getByText("Ada's MacBook Pro"));
});

test("profile_sign_out_everywhere_returns_the_app_to_sign_in", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.ProfilePage);
  await t.screen.findAllByText("Office Windows PC");
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Sign out everywhere" }),
  );
  await t.waitFor(() =>
    assert.ok(relay.state.calls.some((c) => c[0] === "onSignedOut")),
  );
  assert.deepEqual(
    relay.state.calls.filter((c) => c[0] === "signOutEverywhere").length,
    1,
  );
});

test("profile_saving_name_cell_and_a_notice_sends_the_whole_notify_map", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.ProfilePage);
  await t.screen.findAllByText("Office Windows PC");
  t.fireEvent.change(t.screen.getByLabelText("Name"), {
    target: { value: "Ada Mokoena" },
  });
  const group = t.screen.getByRole("group", { name: "A payment run finishes" });
  t.fireEvent.click(t.within(group).getByText("App and WhatsApp"));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await t.waitFor(() =>
    assert.ok(relay.state.calls.some((c) => c[0] === "updateMe")),
  );
  const [, patch] = relay.state.calls.find((c) => c[0] === "updateMe");
  assert.equal(patch.name, "Ada Mokoena");
  assert.deepEqual(patch.notify, {
    needs_person_whatsapp: true,
    agent_or_connection_whatsapp: true,
    payment_run_whatsapp: true,
  });
  await t.waitFor(() => assert.equal(relay.state.name, "Ada Mokoena"));
});

test("profile_an_unusable_cell_number_blocks_save", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.ProfilePage);
  await t.screen.findAllByText("Office Windows PC");
  t.fireEvent.change(t.screen.getByLabelText("Cell number"), {
    target: { value: "call me maybe!" },
  });
  await t.screen.findByText("Use digits, spaces, + - and brackets only.");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await new Promise((r) => setImmediate(r));
  assert.equal(relay.state.calls.filter((c) => c[0] === "updateMe").length, 0);
});

test("profile_a_name_of_no_letters_blocks_save", async () => {
  const t = await tools();
  const relay = fakeRelay();
  mount(t, relay, t.ProfilePage);
  await t.screen.findAllByText("Office Windows PC");
  t.fireEvent.change(t.screen.getByLabelText("Name"), {
    target: { value: "   " },
  });
  await t.screen.findByText("Use a name of 1 to 100 characters.");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await new Promise((r) => setImmediate(r));
  assert.equal(relay.state.calls.filter((c) => c[0] === "updateMe").length, 0);
});

// ---------- activity log ----------

function manyRows(n, from = 0) {
  return Array.from({ length: n }, (_, i) => ({
    id: 5000 - from - i,
    at: "2026-12-11T08:00:00Z",
    actor: { kind: "person", id: ADA, owner_admin_id: null },
    action: "admin.signed_in",
    target: { kind: "admin", id: ADA },
    details: null,
  }));
}

test("activity_who_filter_asks_for_that_person_and_shows_only_their_rows", async () => {
  const t = await tools();
  const relay = fakeRelay();
  relay.addLog("admin.signed_in", { kind: "admin", id: ADA });
  relay.state.log.unshift({
    id: 9999,
    at: "2026-12-11T09:40:00Z",
    actor: { kind: "person", id: THABO, owner_admin_id: null },
    action: "admin.signed_in",
    target: { kind: "admin", id: THABO },
    details: null,
  });
  mount(t, relay, t.ActivityLogPage);
  await t.screen.findAllByText("Signed in");
  assert.equal(t.screen.getAllByText("Thabo N.").length >= 1, true);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Everyone" }));
  const group = t.screen.getByRole("group", { name: "Who" });
  t.fireEvent.click(t.within(group).getByText("Thabo N."));
  await t.waitFor(() =>
    assert.ok(
      relay.state.calls.some(
        (c) => c[0] === "activity" && c[1].who === `person:${THABO}`,
      ),
    ),
  );
  await t.waitFor(() => {
    const body = t.screen.getByRole("table").querySelector("tbody");
    const cells = [...body.querySelectorAll("tr")].map((r) => r.textContent);
    assert.equal(cells.length, 1);
    assert.ok(cells[0].includes("Thabo N."));
  });
});

test("activity_next_fetches_the_next_keyset_page_and_previous_goes_back", async () => {
  const t = await tools();
  const relay = fakeRelay();
  relay.state.activity = async (q) =>
    q.cursor === "c2"
      ? { rows: manyRows(3, 50), next: null }
      : { rows: manyRows(50), next: "c2" };
  mount(t, relay, t.ActivityLogPage);
  await t.screen.findByText("1 to 50");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Next" }));
  await t.screen.findByText("51 to 53");
  assert.ok(
    relay.state.calls.some((c) => c[0] === "activity" && c[1].cursor === "c2"),
  );
  assert.equal(
    t.screen
      .getByRole("button", { name: "Next" })
      .getAttribute("aria-disabled"),
    "true",
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Previous" }));
  await t.screen.findByText("1 to 50");
});

test("activity_changing_a_filter_starts_again_from_the_first_page", async () => {
  const t = await tools();
  const relay = fakeRelay();
  relay.state.activity = async (q) =>
    q.cursor === "c2"
      ? { rows: manyRows(3, 50), next: null }
      : { rows: manyRows(50), next: "c2" };
  mount(t, relay, t.ActivityLogPage);
  await t.screen.findByText("1 to 50");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Next" }));
  await t.screen.findByText("51 to 53");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Everything" }));
  t.fireEvent.click(
    t
      .within(t.screen.getByRole("group", { name: "What" }))
      .getByText("Signed in"),
  );
  await t.screen.findByText("1 to 50");
  const last = relay.state.calls.filter((c) => c[0] === "activity").at(-1)[1];
  assert.equal(last.what, "admin.signed_in");
  assert.equal(last.cursor, undefined);
});

test("activity_an_action_with_no_words_says_made_a_change_not_the_raw_code", async () => {
  const t = await tools();
  const relay = fakeRelay();
  relay.state.log.unshift({
    id: 4242,
    at: "2026-12-11T09:40:00Z",
    actor: { kind: "person", id: ADA, owner_admin_id: null },
    action: "mystery.happened",
    target: { kind: "admin", id: ADA },
    details: null,
  });
  mount(t, relay, t.ActivityLogPage);
  await t.screen.findByText("Made a change");
  assert.equal(t.screen.queryByText(/mystery/), null);
});

test("activity_the_on_column_words_targets_instead_of_showing_raw_ids_and_keys", async () => {
  const t = await tools();
  const relay = fakeRelay();
  const row = (id, action, target, details = null) => ({
    id,
    at: "2026-12-11T09:40:00Z",
    actor: { kind: "person", id: ADA, owner_admin_id: null },
    action,
    target,
    details,
  });
  const computerId = "99999999-9999-9999-9999-999999999999";
  relay.state.log.unshift(
    row(11, "setting.changed", {
      kind: "setting",
      id: "people.stand_in_admin_id",
    }),
    row(
      12,
      "computer.linked",
      { kind: "computer", id: computerId },
      {
        name: "Studio Mac",
      },
    ),
    row(13, "computer.renamed", { kind: "computer", id: computerId }),
    row(14, "connection.connected", {
      kind: "connection",
      id: "whatsapp_business",
    }),
  );
  mount(t, relay, t.ActivityLogPage);
  await t.screen.findByText("The stand-in for approvals");
  assert.ok(t.screen.getByText("Studio Mac"));
  assert.ok(t.screen.getByText("A computer"));
  assert.ok(t.screen.getByText("WhatsApp Business"));
  assert.equal(t.screen.queryByText(/people\.stand_in_admin_id/), null);
  assert.equal(t.screen.queryByText(computerId), null);
});

test("activity_without_the_everything_role_shows_a_clear_no_retry_state", async () => {
  const t = await tools();
  const relay = fakeRelay();
  const { SsApiError } = await import("../api/client.ts");
  relay.api.admins = async () => {
    throw new SsApiError("not_allowed", { status: 403 });
  };
  mount(t, relay, t.ActivityLogPage);
  await t.screen.findByText(
    "Only an admin with the Everything role can see the activity log.",
  );
  assert.equal(t.screen.queryByRole("button", { name: "Try again" }), null);
});

test("activity_the_when_filter_sends_a_from_instant_and_all_time_sends_none", async () => {
  const t = await tools();
  const relay = fakeRelay();
  relay.addLog("admin.signed_in", { kind: "admin", id: ADA });
  mount(t, relay, t.ActivityLogPage);
  await t.screen.findByText("Signed in");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Last 7 days" }));
  t.fireEvent.click(
    t
      .within(t.screen.getByRole("group", { name: "When" }))
      .getByText("All time"),
  );
  await t.waitFor(() => {
    const last = relay.state.calls.filter((c) => c[0] === "activity").at(-1)[1];
    assert.equal(last.from, undefined);
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "All time" }));
  t.fireEvent.click(
    t
      .within(t.screen.getByRole("group", { name: "When" }))
      .getByText("Last 30 days"),
  );
  await t.waitFor(() => {
    const last = relay.state.calls.filter((c) => c[0] === "activity").at(-1)[1];
    assert.equal(last.from, "2026-11-11T10:00:00.000Z");
  });
});

test("use_load_only_the_newest_answer_reaches_the_page", async () => {
  const t = await tools();
  const { useLoad } = await import("./useLoad.ts");
  let resolveFirst;
  let resolveSecond;
  let calls = 0;
  let doReload;
  function Probe() {
    const { value, reload } = useLoad(async () => {
      calls += 1;
      if (calls === 1)
        return new Promise((resolve) => (resolveFirst = resolve));
      return new Promise((resolve) => (resolveSecond = resolve));
    }, "probe");
    doReload = reload;
    return t.createElement(
      "div",
      null,
      value.state === "ready" ? value.data : value.state,
    );
  }
  t.render(t.createElement(Probe));
  await t.act(async () => {
    doReload();
  });
  await t.act(async () => {
    resolveSecond("fresh");
  });
  await t.screen.findByText("fresh");
  await t.act(async () => {
    resolveFirst("stale");
  });
  await new Promise((r) => setImmediate(r));
  assert.ok(t.screen.getByText("fresh"));
  assert.equal(t.screen.queryByText("stale"), null);
});

// ---------- the Settings list and the held items ----------

async function holding(canary, onNavigate) {
  const t = await tools();
  const { SettingsNavProvider, SettingsHolding } = await import(
    "./SettingsLayout.tsx"
  );
  t.render(
    t.createElement(
      SettingsNavProvider,
      { canary, onNavigate },
      t.createElement(SettingsHolding, { id: "plans" }),
    ),
  );
  return t;
}

test("settings_on_canary_a_held_item_opens_and_a_click_goes_to_its_address", async () => {
  const opened = [];
  const t = await holding(true, (p) => opened.push(p));
  assert.ok(t.screen.getByText("Plans and prices", { selector: "h2" }));
  const link = t.screen.getByRole("link", { name: "Rules and timers" });
  assert.equal(link.getAttribute("href"), "#/settings/rules");
  t.fireEvent.click(link);
  assert.deepEqual(opened, ["/settings/rules"]);
  t.fireEvent.click(t.screen.getByRole("link", { name: "My profile" }));
  assert.deepEqual(opened, ["/settings/rules", "/settings/profile"]);
});

test("settings_off_canary_a_held_item_is_switched_off_and_a_built_one_still_goes", async () => {
  const opened = [];
  const t = await holding(false, (p) => opened.push(p));
  const rules = t.screen.getByText("Rules and timers");
  t.fireEvent.click(rules);
  assert.deepEqual(opened, []);
  t.fireEvent.click(t.screen.getByRole("link", { name: "People and access" }));
  assert.deepEqual(opened, ["/settings/people"]);
});
