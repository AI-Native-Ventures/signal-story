import assert from "node:assert/strict";
import test from "node:test";

import {
  designBriefChange,
  designBriefDraftFor,
  designCardState,
  designNeed,
  designerLabel,
  normalizeDesignLink,
  parseWhatsAppDesignBrief,
  parseWhatsAppDesigners,
  storedDesignBriefChange,
} from "./whatsappDesignBrief.ts";
import { readLastDesigner, writeLastDesigner } from "./whatsappDesignerPick.ts";

const AGENT = "ab".repeat(32);
const OTHER = "cd".repeat(32);

function brief(overrides = {}) {
  return parseWhatsAppDesignBrief({
    note: "No website, busy Facebook page.",
    links: ["https://facebook.com/acme"],
    designer: AGENT,
    requestedAt: 1_700_000_000,
    ...overrides,
  });
}

test("a contact's design brief is read leniently and never keeps an unsafe address", () => {
  // GUARD: `canvasUrl`, `siteUrl` and `links` are rendered as clickable addresses. Anything a
  // relay hands over that is not a plain web address must never reach an href.
  const parsed = parseWhatsAppDesignBrief({
    note: "  Wants the booking page first.  ",
    links: [
      "https://facebook.com/acme",
      "javascript:alert(1)",
      "https://facebook.com/acme",
      "not a link",
    ],
    designer: AGENT.toUpperCase(),
    requestedAt: 1_700_000_000,
    startedAt: 1_700_000_100,
    attempts: 2,
    failedReason: "Design was not available",
    canvasUrl: "https://claude.ai/artifact/abc",
    readyAt: 1_700_000_200,
    approvedAt: 1_700_000_300,
    approvedBy: OTHER,
    hostStartedAt: 1_700_000_400,
    hostAttempts: 1,
    hostFailedReason: null,
    siteUrl: "javascript:alert(1)",
    hostedAt: null,
  });
  assert.equal(parsed.note, "Wants the booking page first.");
  assert.deepEqual(parsed.links, ["https://facebook.com/acme"]);
  assert.equal(parsed.designer, AGENT);
  assert.equal(parsed.attempts, 2);
  assert.equal(parsed.canvasUrl, "https://claude.ai/artifact/abc");
  assert.equal(parsed.siteUrl, null, "an unsafe site address is dropped");
  assert.equal(parsed.approvedBy, OTHER);
  assert.equal(parsed.hostFailedReason, null);
  for (const missing of [undefined, null, "x", 3, []]) {
    assert.equal(parseWhatsAppDesignBrief(missing), null, String(missing));
  }
});

test("the designers answer keeps agents with a key and refuses an unreadable body", () => {
  assert.deepEqual(
    parseWhatsAppDesigners({
      designers: [
        { pubkey: AGENT, role: "agent", name: "Designer" },
        { pubkey: AGENT, role: "agent", name: "Again" },
        { pubkey: "short", name: "Bad key" },
        { pubkey: OTHER, role: "agent", name: null },
        null,
      ],
    }),
    [
      { pubkey: AGENT, name: "Designer" },
      { pubkey: OTHER, name: null },
    ],
  );
  assert.throws(() => parseWhatsAppDesigners({}), /unreadable list/u);
  assert.throws(() => parseWhatsAppDesigners(null), /unreadable list/u);
  // A key is never shown to a person.
  assert.equal(
    designerLabel({ pubkey: OTHER, name: null }),
    "An agent with no name yet",
  );
});

test("the form refuses a missing designer and sends the whole brief in one shape", () => {
  // GUARD: `designBriefChange`. Without it a lead moves to Approved for Design with nobody to
  // design it, and the request never reaches an agent.
  const refused = designBriefChange({ designer: "", note: "x", links: [] });
  assert.deepEqual(refused, {
    ok: false,
    field: "designer",
    reason: "Pick who designs it.",
  });
  assert.deepEqual(
    designBriefChange({
      designer: AGENT.toUpperCase(),
      note: "  Two years old, 4.8 stars.\nNo site.  ",
      links: ["  ", "facebook.com/acme", "https://instagram.com/acme/", ""],
    }),
    {
      ok: true,
      change: {
        note: "Two years old, 4.8 stars.\nNo site.",
        links: ["https://facebook.com/acme", "https://instagram.com/acme/"],
        designer: AGENT,
      },
    },
  );
  // No note and no links is a valid brief: the note and links are optional.
  assert.deepEqual(
    designBriefChange({ designer: AGENT, note: " ", links: [] }),
    {
      ok: true,
      change: { note: null, links: [], designer: AGENT },
    },
  );
});

test("the form refuses a bad link, too many links and a note that is too long", () => {
  const base = { designer: AGENT, note: "", links: [] };
  for (const bad of ["my page", "javascript:alert(1)", "preview"]) {
    const result = designBriefChange({ ...base, links: [bad] });
    assert.equal(result.ok, false, bad);
    assert.equal(result.field, "links", bad);
  }
  const nine = Array.from({ length: 9 }, (_, i) => `https://site${i}.example`);
  assert.deepEqual(designBriefChange({ ...base, links: nine }), {
    ok: false,
    field: "links",
    reason: "Add at most 8 links.",
  });
  assert.equal(
    designBriefChange({ ...base, links: nine.slice(0, 8) }).ok,
    true,
  );
  const long = designBriefChange({ ...base, note: "a".repeat(4001) });
  assert.equal(long.ok, false);
  assert.equal(long.field, "note");
  assert.equal(designBriefChange({ ...base, note: "a".repeat(4000) }).ok, true);
  const longLink = designBriefChange({
    ...base,
    links: [`https://example.com/${"a".repeat(500)}`],
  });
  assert.equal(longLink.ok, false);
});

test("the form opens on the stored brief, else on the designer picked last", () => {
  assert.deepEqual(designBriefDraftFor(null, OTHER), {
    designer: OTHER,
    note: "",
    links: [],
  });
  assert.deepEqual(designBriefDraftFor(brief(), OTHER), {
    designer: AGENT,
    note: "No website, busy Facebook page.",
    links: ["https://facebook.com/acme"],
  });
  // A remembered value that is not a key is ignored.
  assert.equal(designBriefDraftFor(null, "garbage").designer, "");
});

test("Try again sends the stored brief unchanged, and not at all without a designer", () => {
  assert.deepEqual(storedDesignBriefChange(brief()), {
    note: "No website, busy Facebook page.",
    links: ["https://facebook.com/acme"],
    designer: AGENT,
  });
  assert.equal(storedDesignBriefChange(brief({ designer: null })), null);
  assert.equal(storedDesignBriefChange(null), null);
});

test("the designer picked last is remembered per community and never throws", () => {
  const memory = new Map();
  const store = {
    getItem: (key) => memory.get(key) ?? null,
    setItem: (key, value) => memory.set(key, value),
  };
  assert.equal(readLastDesigner("alpha", store), null);
  writeLastDesigner("alpha", AGENT.toUpperCase(), store);
  writeLastDesigner("beta", OTHER, store);
  assert.equal(readLastDesigner("alpha", store), AGENT);
  assert.equal(readLastDesigner("beta", store), OTHER);
  assert.equal(readLastDesigner("gamma", store), null);
  // Not a key, or no community: nothing is stored.
  writeLastDesigner("alpha", "garbage", store);
  writeLastDesigner(null, AGENT, store);
  assert.equal(readLastDesigner("alpha", store), AGENT);
  assert.equal(memory.size, 2);
  // A store that throws means no memory, never an error.
  const broken = {
    getItem: () => {
      throw new Error("blocked");
    },
    setItem: () => {
      throw new Error("blocked");
    },
  };
  assert.equal(readLastDesigner("alpha", broken), null);
  assert.doesNotThrow(() => writeLastDesigner("alpha", AGENT, broken));
  assert.equal(readLastDesigner("alpha", null), null);
});

const owner = { canApprove: true, canEdit: true, designerName: "Designer" };
const member = { canApprove: false, canEdit: true, designerName: "Designer" };

test("an approved lead says who it waits for, who is designing, or why it failed", () => {
  assert.deepEqual(
    designCardState(
      { stage: "approved_for_design", designBrief: brief() },
      owner,
    ),
    { phase: "waiting", line: "Waiting for Designer", actions: [] },
  );
  assert.deepEqual(
    designCardState(
      {
        stage: "approved_for_design",
        designBrief: brief({ startedAt: 1_700_000_100, attempts: 1 }),
      },
      owner,
    ),
    { phase: "designing", line: "Designer is designing", actions: [] },
  );
  const failed = {
    stage: "approved_for_design",
    designBrief: brief({ failedReason: "Design was not available" }),
  };
  assert.deepEqual(designCardState(failed, owner), {
    phase: "design_failed",
    line: "Failed: Design was not available",
    actions: ["try_again"],
  });
  // Nobody who cannot edit the lead is offered the retry.
  assert.deepEqual(
    designCardState(failed, { ...owner, canEdit: false }).actions,
    [],
  );
  // An agent that left Outreach still reads as words, never as a key.
  assert.equal(
    designCardState(
      { stage: "approved_for_design", designBrief: brief() },
      { ...owner, designerName: null },
    ).line,
    "Waiting for the designer",
  );
});

test("a design that is ready offers Approve to owners and admins only", () => {
  // GUARD: `canApprove` in `designCardState`. Approving starts the hosting, so a plain member
  // must never be offered it.
  const ready = {
    stage: "design_ready",
    designBrief: brief({
      canvasUrl: "https://claude.ai/artifact/abc",
      readyAt: 1_700_000_200,
    }),
  };
  assert.deepEqual(designCardState(ready, owner), {
    phase: "ready",
    line: null,
    actions: ["open_design", "approve", "redo"],
  });
  assert.deepEqual(designCardState(ready, member).actions, [
    "open_design",
    "redo",
  ]);
  assert.deepEqual(
    designCardState(ready, { ...member, canEdit: false }).actions,
    ["open_design"],
  );
  // No design link yet: there is nothing to open.
  assert.deepEqual(
    designCardState({ stage: "design_ready", designBrief: brief() }, owner)
      .actions,
    ["approve", "redo"],
  );
});

test("an approved design says it is going online, or why hosting failed", () => {
  const hosting = {
    stage: "design_ready",
    designBrief: brief({
      canvasUrl: "https://claude.ai/artifact/abc",
      approvedAt: 1_700_000_300,
    }),
  };
  assert.deepEqual(designCardState(hosting, owner), {
    phase: "hosting",
    line: "Putting it online",
    actions: ["open_design"],
  });
  const failed = {
    stage: "design_ready",
    designBrief: brief({
      canvasUrl: "https://claude.ai/artifact/abc",
      approvedAt: 1_700_000_300,
      hostFailedReason: "Site name is taken",
    }),
  };
  assert.deepEqual(designCardState(failed, owner), {
    phase: "host_failed",
    line: "Failed: Site name is taken",
    actions: ["open_design", "approve_again"],
  });
  assert.deepEqual(designCardState(failed, member).actions, ["open_design"]);
});

test("a lead that is online offers its site, and a lead outside the flow offers nothing", () => {
  for (const stage of ["ready_to_show", "shown"]) {
    assert.deepEqual(
      designCardState(
        {
          stage,
          designBrief: brief({ siteUrl: "https://acme.signalstory.co.za" }),
        },
        owner,
      ),
      { phase: "online", line: null, actions: ["open_site"] },
    );
  }
  assert.deepEqual(
    designCardState({ stage: "ready_to_show", designBrief: brief() }, owner)
      .actions,
    [],
  );
  for (const stage of ["replied", "wants_call", "ready_to_call", "no_thanks"]) {
    assert.equal(designCardState({ stage, designBrief: brief() }, owner), null);
  }
});

test("Needs you asks for a design to approve, then for a design or hosting job that failed", () => {
  const canvas = "https://claude.ai/artifact/abc";
  assert.equal(
    designNeed({
      stage: "design_ready",
      designBrief: brief({ canvasUrl: canvas }),
    }),
    "approve",
  );
  assert.equal(
    designNeed({
      stage: "design_ready",
      designBrief: brief({ canvasUrl: canvas, approvedAt: 1_700_000_300 }),
    }),
    null,
    "an approved design is being hosted, nobody has to act",
  );
  assert.equal(
    designNeed({
      stage: "design_ready",
      designBrief: brief({
        canvasUrl: canvas,
        approvedAt: 1_700_000_300,
        hostFailedReason: "Site name is taken",
      }),
    }),
    "host_failed",
  );
  assert.equal(
    designNeed({
      stage: "approved_for_design",
      designBrief: brief({ failedReason: "Design was not available" }),
    }),
    "design_failed",
  );
  for (const contact of [
    { stage: "approved_for_design", designBrief: brief() },
    { stage: "ready_to_show", designBrief: brief() },
    { stage: "wants_call", designBrief: null },
  ]) {
    assert.equal(designNeed(contact), null, contact.stage);
  }
});

test("a pasted address without a scheme gets https:// before it is sent", () => {
  // GUARD: `normalizeDesignLink` in `designBriefChange`. The relay refuses any link that is
  // not http or https, so without it the owner's usual paste fails the whole move.
  for (const [typed, sent] of [
    ["facebook.com/cornercottage", "https://facebook.com/cornercottage"],
    ["  www.instagram.com/acme  ", "https://www.instagram.com/acme"],
    ["http://old-site.example/page", "http://old-site.example/page"],
    ["HTTPS://Acme.example", "HTTPS://Acme.example"],
  ]) {
    assert.deepEqual(
      normalizeDesignLink(typed),
      { ok: true, link: sent },
      typed,
    );
    const built = designBriefChange({
      designer: AGENT,
      note: "",
      links: [typed],
    });
    assert.equal(built.ok, true, typed);
    assert.deepEqual(built.change.links, [sent], typed);
  }
  assert.deepEqual(normalizeDesignLink("   "), { ok: true, link: null });
  // Not an address even with https:// added: refused, with the row it is in.
  for (const bad of [
    "my page",
    "preview",
    "javascript:alert(1)",
    "ftp://x.example",
  ]) {
    assert.equal(normalizeDesignLink(bad).ok, false, bad);
  }
  const refused = designBriefChange({
    designer: AGENT,
    note: "",
    links: ["facebook.com/acme", "", "my page"],
  });
  assert.equal(refused.ok, false);
  assert.equal(refused.field, "links");
  assert.equal(refused.row, 2, "the error is told on the row that is wrong");
  // Empty rows are dropped and the limits hold after normalizing.
  assert.deepEqual(
    designBriefChange({
      designer: AGENT,
      note: "",
      links: ["", "a.example", "  ", "a.example"],
    }).change.links,
    ["https://a.example"],
  );
  assert.equal(
    designBriefChange({
      designer: AGENT,
      note: "",
      links: [`${"a".repeat(494)}.co`],
    }).ok,
    false,
    "https:// plus the address is over 500 characters",
  );
});
