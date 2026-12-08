import { mkdirSync, writeFileSync } from "node:fs";
import { expect, type Locator, type Page, test } from "@playwright/test";

import { waitForAnimations } from "../helpers/animations";
import {
  COLONY3_AGENT_PUBKEYS,
  installColony3Agents,
  seedColony3AgentsWorking,
  type Colony3AgentsOptions,
} from "../helpers/colony3-agents-fixture";
import { COLONY3_NOW } from "../helpers/colony3Fixture";

/**
 * Colony 3.0 Agents proof. Captures the Agents directory and the single agent
 * page (header and overview, model and runtime, instructions) at the boards'
 * size with the Lerato Social fixture, so `scripts/colony3-compare.mjs` and
 * `scripts/colony3-proof-report.mjs` can lay each capture next to the design.
 * Not a regression gate: it writes PNGs and checks that each state can be
 * reached.
 *
 * COLONY3_PROOF_DIR chooses where the captures land.
 */
const OUT =
  process.env.COLONY3_PROOF_DIR ?? "test-results/colony3-agents-proof";

type Rect = [x: number, y: number, width: number, height: number];
type Capture = {
  name: string;
  /** Reference board the capture is judged against. */
  board: string;
  /** Part of the board the capture covers; the whole board when omitted. */
  refRect?: Rect;
  title: string;
};
const captures: Capture[] = [];

test.describe.configure({ mode: "serial", timeout: 120_000 });

test.afterAll(() => {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(`${OUT}/captures.json`, JSON.stringify(captures, null, 2));
});

/** The profile board's sample times: Aya last started at 13:20, task from 13:02. */
const PROFILE_NOW = "2026-10-23T13:30:00+02:00";

async function openAgents(
  page: Page,
  route: string,
  options: Colony3AgentsOptions & {
    width?: number;
    now?: string;
    ayaWorking?: boolean;
  } = {},
) {
  mkdirSync(OUT, { recursive: true });
  await page.setViewportSize({ width: options.width ?? 1440, height: 960 });
  await page.clock.setFixedTime(new Date(options.now ?? COLONY3_NOW));
  await installColony3Agents(page, options);
  await page.goto(route);
  await expect(page.getByTestId("app-sidebar")).toBeVisible();
  await seedColony3AgentsWorking(
    page,
    options.ayaWorking ? { aya: { startedAgoMs: 28 * 60_000 } } : {},
  );
  await page.waitForTimeout(1500);
  await waitForAnimations(page);
}

async function shot(
  page: Page,
  capture: Capture,
  target?: Locator | { x: number; y: number; width: number; height: number },
) {
  await waitForAnimations(page);
  const path = `${OUT}/${capture.name}.png`;
  if (target && "screenshot" in target) {
    const box = await target.boundingBox();
    if (!box) throw new Error(`No box to capture for ${capture.name}`);
    await page.screenshot({
      animations: "disabled",
      clip: {
        x: Math.round(box.x),
        y: Math.round(box.y),
        width: Math.round(box.width),
        height: Math.round(box.height),
      },
      path,
    });
  } else {
    await page.screenshot({ animations: "disabled", clip: target, path });
  }
  captures.push(capture);
}

test("Agent profile board", async ({ page }) => {
  await openAgents(page, `/#/team/detail/${COLONY3_AGENT_PUBKEYS.aya}`, {
    ayaLastStartedAt: "2026-10-23T13:20:00+02:00",
    ayaNeedsRestart: true,
    ayaWorking: true,
    now: PROFILE_NOW,
  });
  await expect(page.getByTestId("agent-profile")).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Aya", level: 1 }),
  ).toBeVisible();
  await shot(page, {
    name: "AgentProfile",
    board: "AgentProfile",
    title: "Agent profile: header and overview (the rail is cut)",
  });
});

const PART_WIDTH = 1192;

test("Agent profile cards", async ({ page }) => {
  await openAgents(page, `/#/team/detail/${COLONY3_AGENT_PUBKEYS.aya}`, {
    ayaLastStartedAt: "2026-10-23T13:20:00+02:00",
    ayaWorking: true,
    now: PROFILE_NOW,
    width: PART_WIDTH,
  });
  await expect(page.getByTestId("agent-profile")).toBeVisible();
  const overview = page.getByTestId("agent-overview");
  for (const [id, label] of [
    ["current-work", "current-work"],
    ["who", "instructions-access"],
    ["last-error", "last-problem"],
  ]) {
    const card = page.locator(`[aria-labelledby="${id}"]`);
    await card.scrollIntoViewIfNeeded();
    await expect(card).toBeVisible();
    await shot(
      page,
      {
        name: `AgentProfile-${label}`,
        board: "AgentPageSimple",
        title: `Agent profile card: ${label}`,
      },
      card,
    );
  }
  await expect(overview).toBeVisible();
});

test("Agent AI summary keeps support details collapsed", async ({ page }) => {
  await openAgents(page, `/#/team/detail/${COLONY3_AGENT_PUBKEYS.aya}`, {
    width: PART_WIDTH,
  });
  const ai = page.getByTestId("agent-model-selection");
  await ai.scrollIntoViewIfNeeded();
  await expect(ai).toBeVisible();
  await expect(ai.getByText("GPT-4o", { exact: true })).toBeVisible();
  await expect(ai.getByText("Codex", { exact: true })).toBeVisible();
  await expect(page.getByTestId("agent-technical-details")).not.toHaveAttribute(
    "open",
    "",
  );
  await shot(
    page,
    {
      name: "AgentRuntime-summary",
      board: "AgentPageSimple",
      title: "Agent AI summary with support details collapsed",
    },
    ai,
  );
});

test("Agent instructions editor", async ({ page }) => {
  await openAgents(page, `/#/team/detail/${COLONY3_AGENT_PUBKEYS.aya}`, {
    width: PART_WIDTH,
  });
  const editor = page.getByTestId("agent-system-instructions");
  await editor.scrollIntoViewIfNeeded();
  // The board shows an edit in progress; a trailing space is invisible.
  await editor.fill(`${await editor.inputValue()} `);
  const form = page.getByTestId("agent-instructions");
  await form.scrollIntoViewIfNeeded();
  await expect(
    page.getByText("Unsaved changes · applies on the next start"),
  ).toBeVisible();
  await shot(
    page,
    {
      name: "AgentInstructions-form",
      board: "AgentInstructions-tall",
      refRect: [568, 224, 832, 761],
      title: "Agent instructions: the editor",
    },
    form,
  );
});

test("Employee board shows the same one page", async ({ page }) => {
  // The owner replaced the Employee tabs (salary, duties, history, workers)
  // with the agent page, so this capture is the page, not a copy of the board.
  await openAgents(page, `/#/team/detail/${COLONY3_AGENT_PUBKEYS.scout}`, {
    now: PROFILE_NOW,
  });
  await expect(page.getByTestId("agent-profile")).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Scout", level: 1 }),
  ).toBeVisible();
  await expect(page.getByTestId("agent-page-breadcrumb")).toContainText(
    "Company/Team/Scout",
  );
  await shot(page, {
    name: "Employee",
    board: "Employee",
    title:
      "Employee: the same one agent page (tabs, salary, duties and history are cut)",
  });
});
