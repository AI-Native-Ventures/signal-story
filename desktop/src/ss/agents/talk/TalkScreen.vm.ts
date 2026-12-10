import type { AgentFrameAgent } from "../AgentFrame.tsx";

// The view model of the page where a person talks to one agent (admin/AgentChat), and of the panel inside it that the Campaign
// Conversation tab reuses for Discuss with Scout.

export type TalkMessage = {
  /** Who said it. */
  from: "you" | "agent";
  text: string;
  /** Answers the agent offers to its question, shown under the thread while this is the last message. */
  quickAnswers?: string[];
};

export type TalkVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** The header every one-agent page shares; the thread names the agent from it. */
  agent: AgentFrameAgent;
  messages: TalkMessage[];
  /** What the agent can see: "Its instructions" and "14". */
  canSee: { label: string; value: string }[];
  /** What it cannot do. */
  cannot: string[];
  /** What the chat is about, when it is about something ("3 prospects selected"). Drawn only when given. */
  scope?: { label: string };
  /** A message was sent and the agent has not answered. The Mac answers through a job, so this can last minutes. */
  pending: boolean;
};

/** What the panel needs: the thread, who it is with, its scope and whether an answer is awaited. */
export type TalkPanelVm = Pick<TalkVm, "messages" | "scope" | "pending"> & {
  agent: Pick<AgentFrameAgent, "name">;
};
