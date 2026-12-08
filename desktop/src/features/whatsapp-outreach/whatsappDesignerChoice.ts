/**
 * Who can design a lead, and who is chosen when nobody has chosen yet. The company's own
 * agents are all offered; the ones already in the Outreach channel are marked, and the rest are
 * added to Outreach when the lead is approved, so a designer never has to be set up first.
 */
import type { AgentPersona } from "@/shared/api/personaTypes";
import type { ManagedAgent } from "@/shared/api/types";
import type { WhatsAppDesigner } from "./whatsappDesignBrief";

export type DesignerOption = Readonly<{
  pubkey: string;
  name: string;
  /** Already a member of the Outreach channel, so the relay accepts it as a designer. */
  inOutreach: boolean;
  /** The agent runs Claude, the only runtime that can make a design. `null` when unknown. */
  runsClaude: boolean | null;
  /** The agent on this Mac, when it is one. Only a local agent can be added to Outreach here. */
  agent: ManagedAgent | null;
  /** Name of the persona the agent was made from, for the default choice. */
  personaName: string | null;
}>;

/** The built-in head the design work is given to when nobody picked another. */
export const DEFAULT_DESIGNER_ROLE = "Head of Brand";

function key(value: string | null | undefined): string {
  return (value ?? "").trim().replace(/\s+/gu, " ").toLowerCase();
}

/** True when the agent's harness is Claude (`claude-agent-acp`). */
export function agentRunsClaude(
  agent: Pick<ManagedAgent, "agentCommand" | "runtime" | "runningRuntimeId">,
): boolean {
  return (
    /claude/iu.test(agent.agentCommand ?? "") ||
    agent.runtime === "claude" ||
    agent.runningRuntimeId === "claude"
  );
}

/**
 * Every agent that can be picked: the company's agents on this Mac, then agents the relay lists
 * in Outreach that are not on this Mac. Local agents come first, in the order given.
 */
export function designerOptions(input: {
  agents: readonly ManagedAgent[];
  personas: readonly Pick<AgentPersona, "id" | "displayName">[];
  outreach: readonly WhatsAppDesigner[];
}): DesignerOption[] {
  const inOutreach = new Set(input.outreach.map((agent) => agent.pubkey));
  const personaName = new Map(
    input.personas.map((persona) => [persona.id, persona.displayName]),
  );
  const options: DesignerOption[] = [];
  const seen = new Set<string>();
  for (const agent of input.agents) {
    const pubkey = agent.pubkey.toLowerCase();
    if (seen.has(pubkey)) continue;
    seen.add(pubkey);
    options.push({
      pubkey,
      name: agent.name.trim() || "An agent with no name yet",
      inOutreach: inOutreach.has(pubkey),
      runsClaude: agentRunsClaude(agent),
      agent,
      personaName: agent.personaId
        ? (personaName.get(agent.personaId) ?? null)
        : null,
    });
  }
  for (const agent of input.outreach) {
    if (seen.has(agent.pubkey)) continue;
    seen.add(agent.pubkey);
    options.push({
      pubkey: agent.pubkey,
      name: agent.name?.trim() || "An agent with no name yet",
      inOutreach: true,
      runsClaude: null,
      agent: null,
      personaName: null,
    });
  }
  return options;
}

/**
 * The designer to start on. What the person picked last, while that agent is still offered;
 * else the Head of Brand (by its built-in persona, then by its name); else the first agent that
 * runs Claude. Among equals an agent already in Outreach comes first. `null` when none fits.
 */
export function defaultDesigner(
  options: readonly DesignerOption[],
  remembered?: string | null,
): string | null {
  const last = remembered?.toLowerCase();
  if (last && options.some((option) => option.pubkey === last)) return last;
  const role = key(DEFAULT_DESIGNER_ROLE);
  const first = (matches: (option: DesignerOption) => boolean) => {
    const found = options.filter(matches);
    return (found.find((option) => option.inOutreach) ?? found[0])?.pubkey;
  };
  return (
    first((option) => key(option.personaName) === role) ??
    first((option) => key(option.name) === role) ??
    first((option) => option.runsClaude === true) ??
    null
  );
}

/** One line under the picker for the chosen agent, or `null` when there is nothing to say. */
export function designerNote(
  option: DesignerOption | undefined,
): string | null {
  if (!option) return null;
  if (option.runsClaude === false) {
    return "This agent does not run Claude, so it cannot make a design.";
  }
  if (!option.inOutreach && option.agent) {
    return "It will be added to Outreach when you save.";
  }
  return null;
}
