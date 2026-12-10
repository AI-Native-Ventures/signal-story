/** One agent's own test mode switch (owner ruling: test mode is global AND per agent). */
export type TestModeAgent = {
  id: string;
  /** The name shown beside the switch, for example "Messenger". */
  name: string;
  /** This agent is in test mode on its own, whatever the global switch says. */
  testMode: boolean;
};

/**
 * The Test mode panel's view model. `global` is the switch for every agent (the banner and the Test mode block follow it).
 * `agents` are the per-agent switches. The board being redrawn for them is not here yet, so the fixtures leave them out
 * and the block draws no agent rows until the list is given.
 */
export type TestModeVm = {
  global: boolean;
  agents?: TestModeAgent[];
};
