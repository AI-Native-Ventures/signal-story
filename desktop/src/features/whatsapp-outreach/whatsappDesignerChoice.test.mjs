import assert from "node:assert/strict";
import test from "node:test";

import {
  agentRunsClaude,
  defaultDesigner,
  designerNote,
  designerOptions,
} from "./whatsappDesignerChoice.ts";

const BRAND = "b1".repeat(32);
const SCOUT = "d5".repeat(32);
const CODEX = "c0".repeat(32);
const SKETCHER = "0d".repeat(32);

function agent(pubkey, name, extra = {}) {
  return {
    pubkey,
    name,
    personaId: null,
    runtime: null,
    agentCommand: "claude-agent-acp",
    runningRuntimeId: null,
    ...extra,
  };
}

const personas = [
  { id: "persona-brand", displayName: "Head of Brand" },
  { id: "persona-other", displayName: "Scout" },
];

test("an agent runs Claude by its harness command, runtime or running runtime", () => {
  assert.equal(agentRunsClaude(agent(BRAND, "x")), true);
  assert.equal(
    agentRunsClaude(
      agent(BRAND, "x", { agentCommand: "codex-acp", runtime: "claude" }),
    ),
    true,
  );
  assert.equal(
    agentRunsClaude(
      agent(BRAND, "x", {
        agentCommand: "codex-acp",
        runningRuntimeId: "claude",
      }),
    ),
    true,
  );
  assert.equal(
    agentRunsClaude(agent(BRAND, "x", { agentCommand: "codex-acp" })),
    false,
  );
});

test("every company agent is offered, with Outreach members marked and extra Outreach agents added", () => {
  const options = designerOptions({
    agents: [
      agent(BRAND, "Mina", { personaId: "persona-brand" }),
      agent(SCOUT, "Scout"),
    ],
    personas,
    outreach: [
      { pubkey: SCOUT, name: "Scout" },
      { pubkey: SKETCHER, name: null },
    ],
  });
  assert.deepEqual(
    options.map((option) => [option.pubkey, option.name, option.inOutreach]),
    [
      [BRAND, "Mina", false],
      [SCOUT, "Scout", true],
      [SKETCHER, "An agent with no name yet", true],
    ],
  );
  assert.equal(options[0].personaName, "Head of Brand");
  assert.equal(options[0].agent.pubkey, BRAND);
  assert.equal(options[2].agent, null);
  assert.equal(options[2].runsClaude, null);
});

test("the Head of Brand is chosen first by its persona, then by its name, then any Claude agent", () => {
  // GUARD: `defaultDesigner`. Without it the form opens with nobody chosen and the owner has to
  // hire or pick an agent before the first design can start.
  const byPersona = designerOptions({
    agents: [
      agent(SCOUT, "Scout"),
      agent(BRAND, "Mina", { personaId: "persona-brand" }),
    ],
    personas,
    outreach: [],
  });
  assert.equal(defaultDesigner(byPersona), BRAND);

  const byName = designerOptions({
    agents: [agent(SCOUT, "Scout"), agent(BRAND, "  head of  BRAND ")],
    personas,
    outreach: [],
  });
  assert.equal(defaultDesigner(byName), BRAND);

  const byClaude = designerOptions({
    agents: [
      agent(CODEX, "Codex helper", { agentCommand: "codex-acp" }),
      agent(SCOUT, "Scout"),
    ],
    personas,
    outreach: [],
  });
  assert.equal(defaultDesigner(byClaude), SCOUT);

  // The persona wins over a name, and the Outreach member wins between two heads.
  const two = designerOptions({
    agents: [
      agent(CODEX, "Head of Brand", { agentCommand: "codex-acp" }),
      agent(BRAND, "Mina", { personaId: "persona-brand" }),
    ],
    personas,
    outreach: [],
  });
  assert.equal(defaultDesigner(two), BRAND);
  const heads = designerOptions({
    agents: [
      agent(SCOUT, "Mina", { personaId: "persona-brand" }),
      agent(BRAND, "Mina 2", { personaId: "persona-brand" }),
    ],
    personas,
    outreach: [{ pubkey: BRAND, name: "Mina 2" }],
  });
  assert.equal(defaultDesigner(heads), BRAND);

  // Nobody fits: none chosen.
  assert.equal(
    defaultDesigner(
      designerOptions({
        agents: [agent(CODEX, "Codex helper", { agentCommand: "codex-acp" })],
        personas,
        outreach: [],
      }),
    ),
    null,
  );
  assert.equal(defaultDesigner([]), null);
});

test("the designer picked last stays chosen while that agent is still offered", () => {
  const options = designerOptions({
    agents: [
      agent(BRAND, "Mina", { personaId: "persona-brand" }),
      agent(SCOUT, "Scout"),
    ],
    personas,
    outreach: [],
  });
  assert.equal(defaultDesigner(options, SCOUT.toUpperCase()), SCOUT);
  // An agent that is gone is not kept.
  assert.equal(defaultDesigner(options, SKETCHER), BRAND);
  assert.equal(defaultDesigner(options, null), BRAND);
});

test("the note says what happens to the chosen agent, and nothing when it is ready", () => {
  const [outside, inside, other] = designerOptions({
    agents: [
      agent(BRAND, "Mina"),
      agent(SCOUT, "Scout"),
      agent(CODEX, "Codex helper", { agentCommand: "codex-acp" }),
    ],
    personas,
    outreach: [{ pubkey: SCOUT, name: "Scout" }],
  });
  assert.equal(
    designerNote(outside),
    "It will be added to Outreach when you save.",
  );
  assert.equal(designerNote(inside), null);
  assert.equal(
    designerNote(other),
    "This agent does not run Claude, so it cannot make a design.",
  );
  assert.equal(designerNote(undefined), null);
});
