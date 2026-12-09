import type { AgentName } from "@signal-story/ui";
import type { BrowserChromeVm } from "../BrowserShell.vm.ts";

// admin/Browser: what the agents' browser is doing now. Plain data; the screen draws it and changes none of it.

/** What an item in the left lists says the agent is doing with its tab. */
export type NowItemState = "asks_to_schedule" | "reading_only";

export type NowItem = {
  id: string;
  agent: AgentName;
  /** The site or page the agent is on: "Meta Business Suite", "facebook.com/sunriseupholstery". */
  site: string;
  /** What it is doing there. */
  doing: string;
  state: NowItemState;
};

/** The page the driving agent is looking at: a planner with the posts it has added. */
export type PlannerVm = {
  title: string;
  week: string;
  posts: { when: string; text: string }[];
  /** The button the agent is about to press. */
  target: string;
};

/** The four checks made before any ask. Three are drawn on the board. */
export type AskCheckKey = "page" | "words_and_picture" | "not_there_already";

export type AskCardVm = {
  /** Who asks: "Publisher asks". */
  agent: AgentName;
  /** The question: "Schedule 3 posts for Royal Funeral Services?" */
  title: string;
  /** Every check, passed or not, with the line under it. */
  checks: { key: AskCheckKey; done: boolean; detail: string }[];
  /** "Stop asking for this client" is on. */
  stopAsking: boolean;
};

export type NowStep = { time: string; text: string };

export type NowVm = BrowserChromeVm & {
  waiting: NowItem[];
  working: NowItem[];
  next: string[];
  driven: {
    /** The item the frame shows: one of `waiting` or `working`. */
    itemId: string;
    agent: AgentName;
    /** The address in the frame's strip. */
    url: string;
    /** The agent has stopped at a button and waits for a person. */
    state: "stopped_at_a_button";
    planner: PlannerVm;
    ask: AskCardVm;
    steps: NowStep[];
  };
};
