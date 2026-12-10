// The view model for admin/ChannelNew: the form that makes a channel. Plain data only
// (ui-refs/fixtures/admin/ChannelNew.json is this object).

export type AgentSlug =
  | "designer"
  | "publisher"
  | "success"
  | "bookkeeper"
  | "scout"
  | "messenger"
  | "support";

/** The agent chips in the order the board draws them. */
export const AGENT_ORDER: readonly AgentSlug[] = [
  "designer",
  "publisher",
  "success",
  "bookkeeper",
  "scout",
  "messenger",
  "support",
];

/** When agents post in the channel. */
export type PostWhen = {
  /** Work on it starts. */
  start: boolean;
  /** Something needs a person. */
  needsPerson: boolean;
  /** Work is finished. */
  finished: boolean;
};

/** How much the owner wants to hear about it: only when named, on every new thread, or never. */
export type TellMe = "named" | "every_thread" | "never";

/** What the server (or the screen) says is wrong with the name. */
export type NewChannelError = "name_taken" | "name_empty";

export type NewChannelVm = {
  /** The red count on the "Needs a person" row of the admin nav. */
  needsCount: number;
  name: string;
  purpose: string;
  /** Which agents are in the channel. The screen draws them in `AGENT_ORDER`, whatever order the keys are in. */
  agents: Record<AgentSlug, boolean>;
  postWhen: PostWhen;
  tellMe: TellMe;
  error?: NewChannelError;
};

/** What "Make the channel" hands over. */
export type NewChannelDraft = {
  /** The name as typed, trimmed. */
  name: string;
  /** The name as a channel address: "Going live" becomes "going-live". */
  slug: string;
  purpose: string;
  /** The agents that are on, in board order. */
  agents: AgentSlug[];
  postWhen: PostWhen;
  tellMe: TellMe;
};

/** The agents of a VM in the order the board draws them (agents the VM does not list are left out). */
export function agentOrder(vm: Pick<NewChannelVm, "agents">): AgentSlug[] {
  return AGENT_ORDER.filter((slug) => Object.hasOwn(vm.agents, slug));
}

/**
 * A channel name as its address: lower case, letters and digits only, every run of anything else one hyphen, none at
 * either end. "Going live" is "going-live"; "  Q&A / Money  " is "q-a-money". Accents are dropped ("Café" is "cafe").
 */
export function slugOf(name: string): string {
  return name
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

/** A new form: no name, nobody in the channel yet, agents post on all three events, tell me only when I am named. */
export function emptyVm(): NewChannelVm {
  return {
    needsCount: 0,
    name: "",
    purpose: "",
    agents: Object.fromEntries(
      AGENT_ORDER.map((slug) => [slug, false]),
    ) as Record<AgentSlug, boolean>,
    postWhen: { start: true, needsPerson: true, finished: true },
    tellMe: "named",
  };
}

/** The draft a form holds, ready to hand over: the name trimmed and turned into its address, the agents that are on. */
export function toDraft(form: {
  name: string;
  purpose: string;
  agents: Record<AgentSlug, boolean>;
  postWhen: PostWhen;
  tellMe: TellMe;
}): NewChannelDraft {
  const name = form.name.trim();
  return {
    name,
    slug: slugOf(name),
    purpose: form.purpose.trim(),
    agents: AGENT_ORDER.filter((slug) => form.agents[slug] === true),
    postWhen: { ...form.postWhen },
    tellMe: form.tellMe,
  };
}
