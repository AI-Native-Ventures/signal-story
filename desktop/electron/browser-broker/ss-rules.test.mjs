import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  buyAddress,
  classifyAction,
  classifyElement,
  ctxForSite,
  knownActions,
} from "./ss-rules.mjs";

const goldenPath = fileURLToPath(
  new URL(
    "../../../ui-refs/fixtures/admin/browser-rules.golden.json",
    import.meta.url,
  ),
);
const golden = JSON.parse(readFileSync(goldenPath, "utf8"));

const namesOf = (row) => [
  row.key,
  ...row.action_keys,
  ...row.example_actions,
  ...(row.scheduling_actions ?? []),
];

test("broker agrees with the golden table", () => {
  assert.equal(golden.rows.length, 8);
  for (const row of golden.rows)
    for (const a of namesOf(row))
      assert.equal(classifyAction(a, {}), row.decision, a);
  assert.equal(classifyAction("something_new", {}), "ask_always");
});

test("the golden table and the broker list the same names, both ways", () => {
  const goldenNames = new Set(
    golden.rows.flatMap(namesOf).map((n) => n.trim().toLowerCase()),
  );
  const brokerNames = new Set(knownActions());
  for (const n of brokerNames)
    assert.ok(goldenNames.has(n), `broker name missing from golden: ${n}`);
  for (const n of goldenNames)
    assert.ok(brokerNames.has(n), `golden name missing from broker: ${n}`);
});

test("case and outer spaces do not matter", () => {
  assert.equal(classifyAction("  READ_PAGE ", {}), "go");
  assert.equal(classifyAction("Sign In", {}), "hand_over");
});

test("anything that is not a known text asks, never goes", () => {
  for (const bad of [
    undefined,
    null,
    42,
    {},
    [],
    "",
    "   ",
    "__proto__",
    "constructor",
    "toString",
    "hasOwnProperty",
    "read_page\u0000",
    "read_page extra",
  ])
    assert.equal(classifyAction(bad, {}), "ask_always", String(bad));
  assert.equal(classifyAction("read_page"), "go", "ctx is optional");
  assert.equal(classifyAction("read_page", null), "go", "null ctx");
  assert.equal(classifyAction("schedule_post", "trusted"), "ask_until_trusted");
});

test("trust lifts only the send row, and only as far as its scope", () => {
  const trusted = { siteTrusted: true };
  assert.equal(classifyAction("schedule_post", trusted), "go");
  assert.equal(classifyAction("send_post_schedule", trusted), "go");
  assert.equal(classifyAction("Schedule a week of posts", trusted), "go");
  assert.equal(classifyAction("answer_review", trusted), "ask_until_trusted");
  const anything = { siteTrusted: true, scope: "anything" };
  assert.equal(classifyAction("answer_review", anything), "go");
  assert.equal(classifyAction("schedule_post", anything), "go");
  // An unknown scope is the narrow one.
  assert.equal(
    classifyAction("answer_review", { siteTrusted: true, scope: "everything" }),
    "ask_until_trusted",
  );
  // Scope alone is not trust.
  assert.equal(
    classifyAction("schedule_post", { scope: "anything" }),
    "ask_until_trusted",
  );
  // Only a real true counts.
  for (const v of ["true", 1, "yes", {}])
    assert.equal(
      classifyAction("schedule_post", { siteTrusted: v }),
      "ask_until_trusted",
      String(v),
    );
});

test("trust never lifts settings, delete, payment, passwords or unknown things", () => {
  const anything = { siteTrusted: true, scope: "anything" };
  for (const [name, want] of [
    ["change_settings", "ask_always"],
    ["change_opening_hours", "ask_always"],
    ["delete", "ask_always"],
    ["remove_post", "ask_always"],
    ["buy_address", "go_up_to_cap"],
    ["enter_card", "hand_over"],
    ["new_subscription", "hand_over"],
    ["sign_in", "hand_over"],
    ["enter_code", "hand_over"],
    ["robot_check", "hand_over"],
    ["something_new", "ask_always"],
  ])
    assert.equal(classifyAction(name, anything), want, name);
});

test("buying an address stays under the cap and the balance", () => {
  assert.equal(buyAddress(20000, 20000, 50000), "go");
  assert.equal(buyAddress(20001, 20000, 50000), "ask");
  assert.equal(buyAddress(20000, 20000, 19999), "ask");
  for (const bad of [
    [0, 20000, 50000],
    [-1, 20000, 50000],
    [100, -1, 50000],
    [100, 20000, -1],
    [1.5, 20000, 50000],
    [Number.NaN, 20000, 50000],
    ["100", 20000, 50000],
    [100, Number.POSITIVE_INFINITY, 50000],
    [undefined, 20000, 50000],
  ])
    assert.equal(buyAddress(...bad), "ask", JSON.stringify(bad));
});

const click = (name, extra = {}) => ({
  action: "click",
  element: { role: "button", name, ...extra },
  page: { origin: "https://shop.example" },
});

test("an element is classified through Signal Story's classifier, strictest first", () => {
  assert.equal(classifyElement({ action: "read" }).decision, "go");
  assert.equal(classifyElement(click("Next")).decision, "go");
  assert.equal(classifyElement(click("Pay now")).decision, "hand_over");
  assert.equal(classifyElement(click("Add card")).decision, "hand_over");
  assert.equal(classifyElement(click("Delete account")).decision, "ask_always");
  assert.equal(classifyElement(click("Allow all")).decision, "ask_always");
  assert.equal(classifyElement(click("Publish")).decision, "ask_until_trusted");
  assert.equal(
    classifyElement({
      action: "type",
      element: { role: "textbox", name: "Password", inputType: "password" },
      text: "x",
    }).decision,
    "hand_over",
  );
  // Colony's refusal is kept beside the decision, so a caller cannot lose it.
  const refused = classifyElement({
    action: "click",
    element: { role: "link", name: "Open", href: "javascript:alert(1)" },
  });
  assert.equal(refused.colony.decision, "deny");
  assert.notEqual(refused.decision, "go");
});

test("a trusted site lifts a plain send click only for the wide scope", () => {
  const narrow = { siteTrusted: true };
  const wide = { siteTrusted: true, scope: "anything" };
  assert.equal(
    classifyElement(click("Publish"), narrow).decision,
    "ask_until_trusted",
  );
  assert.equal(classifyElement(click("Publish"), wide).decision, "go");
  assert.equal(classifyElement(click("Pay now"), wide).decision, "hand_over");
  assert.equal(
    classifyElement(click("Delete account"), wide).decision,
    "ask_always",
  );
});

test("an error inside the classifier hands over", () => {
  const hostile = {
    get action() {
      throw new Error("boom");
    },
  };
  assert.equal(classifyElement(hostile).decision, "hand_over");
  assert.equal(classifyElement(null).decision, "hand_over");
  assert.equal(classifyElement("click").decision, "hand_over");
});

test("site trust comes from Signal Story's send-rule store and fails closed", async () => {
  const store = {
    has: async (business, origin) =>
      business === "b1" && origin === "https://www.facebook.com",
  };
  assert.deepEqual(
    await ctxForSite({
      store,
      businessId: "b1",
      origin: "https://www.facebook.com",
    }),
    { siteTrusted: true, scope: "scheduling_only" },
  );
  assert.deepEqual(
    await ctxForSite({
      store,
      businessId: "b1",
      origin: "https://www.facebook.com",
      scope: "anything",
    }),
    { siteTrusted: true, scope: "anything" },
  );
  assert.equal(
    (
      await ctxForSite({
        store,
        businessId: "b2",
        origin: "https://www.facebook.com",
      })
    ).siteTrusted,
    false,
  );
  const broken = {
    has: async () => {
      throw new Error("disk");
    },
  };
  assert.equal(
    (
      await ctxForSite({
        store: broken,
        businessId: "b1",
        origin: "https://www.facebook.com",
      })
    ).siteTrusted,
    false,
  );
  assert.equal((await ctxForSite({})).siteTrusted, false);
});

test("the golden table pins the trust lift, name by name", () => {
  const trusted = { siteTrusted: true };
  const wide = { siteTrusted: true, scope: "anything" };
  let lifted = 0;
  let held = 0;
  for (const row of golden.rows) {
    const scheduling = new Set(
      (row.scheduling_actions ?? []).map((n) => n.trim().toLowerCase()),
    );
    for (const name of namesOf(row)) {
      const key = name.trim().toLowerCase();
      const narrow = classifyAction(name, trusted);
      if (row.decision === "ask_until_trusted") {
        // Scheduling-only trust lifts exactly the names the golden file lists.
        assert.equal(
          narrow,
          scheduling.has(key) ? "go" : "ask_until_trusted",
          `narrow trust: ${name}`,
        );
        if (scheduling.has(key)) lifted += 1;
        else held += 1;
        // The wide scope lifts the whole row.
        assert.equal(classifyAction(name, wide), "go", `wide trust: ${name}`);
      } else {
        // Trust never moves any other row, in either scope.
        assert.equal(narrow, row.decision, `trusted: ${name}`);
        assert.equal(classifyAction(name, wide), row.decision, `wide: ${name}`);
        assert.equal(
          (row.scheduling_actions ?? []).length,
          0,
          `${row.key} must not list scheduling actions`,
        );
      }
    }
  }
  // Guards against the loop passing because the golden file lost its send row.
  assert.ok(lifted >= 3, `lifted ${lifted}`);
  assert.ok(held >= 2, `held ${held}`);
});
