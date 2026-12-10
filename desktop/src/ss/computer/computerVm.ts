import { t } from "@signal-story/i18n";
import type { AgentName } from "@signal-story/ui";
import type {
  ComputerAgentRow,
  ComputerListRow,
  ComputerVm,
} from "../screens/Computer.vm.ts";
import { formatBytes } from "./buildsFolder.ts";
import type { ComputerRecord, ComputersResponse } from "./types.ts";

/**
 * The seven agents in the order the Computer board lists them. The relay sorts its list the same way
 * (`AGENT_ORDER` in `computers.rs`); both are pinned to `ui-refs/fixtures/admin/Computer.json` by a test.
 */
export const AGENT_ORDER: readonly AgentName[] = [
  "scout",
  "designer",
  "publisher",
  "messenger",
  "support",
  "success",
  "bookkeeper",
];

/** Settings that are not stored anywhere in Phase 1: the screen shows them and keeps them for the session only. */
export type ComputerPreferences = {
  keepAwake: boolean;
  openAtStart: boolean;
  pluggedInOnly: boolean;
  offHours: number;
};

export const DEFAULT_PREFERENCES: ComputerPreferences = {
  keepAwake: true,
  openAtStart: true,
  pluggedInOnly: false,
  offHours: 12,
};

export type ComputerVmInput = {
  response: ComputersResponse;
  takeoverMinutes: number;
  preferences: ComputerPreferences;
  /** A newer app version on the canary channel (Task 20), when there is one. */
  updateTo?: string;
  needsCount?: number;
};

function listRow(c: ComputerRecord): ComputerListRow {
  return {
    id: c.id,
    name: c.name,
    note: c.thisComputer ? t("computer.thisOne") : "",
    agents:
      c.role === "home" ? t("computer.agentsAll") : t("computer.agentsStandBy"),
    status: !c.online
      ? "offline"
      : c.role === "home"
        ? "working"
        : "standing-by",
  };
}

/**
 * The Computer screen's view model from the list answer. Returns `undefined` when this device is not one of the
 * computers yet (the first run has not been done): the app shows the first run instead.
 */
export function toComputerVm(input: ComputerVmInput): ComputerVm | undefined {
  const { computers } = input.response;
  const here = computers.find((c) => c.thisComputer);
  if (!here) return undefined;
  const homeOf = new Map<string, string>();
  for (const c of computers)
    for (const slug of c.agents) homeOf.set(slug, c.name);
  const agents: ComputerAgentRow[] = AGENT_ORDER.map((agent) => ({
    agent,
    name: t(`status.agents.${agent}`),
    role: t(`computer.agentRoles.${agent}`),
    runsOn: homeOf.get(agent) ?? "",
  }));
  return {
    needsCount: input.needsCount,
    computers: computers.map(listRow),
    takeoverMinutes: input.takeoverMinutes,
    here: {
      name: here.name,
      online: here.online,
      // No computer reports its power state in Phase 1: an online computer is shown as awake.
      awake: here.online,
      version: here.appVersion,
      updateTo: input.updateTo,
      buildsFolder:
        here.buildsFolder === ""
          ? t("computer.here.noFolder")
          : `${here.buildsFolder}, ${formatBytes(here.buildsFolderBytes)}`,
      jobsWaiting: here.jobsWaiting,
    },
    agents,
    ...input.preferences,
  };
}
