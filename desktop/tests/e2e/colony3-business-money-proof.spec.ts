import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { expect, type Locator, type Page, test } from "@playwright/test";
import {
  finalizeEvent,
  generateSecretKey,
  getPublicKey,
} from "nostr-tools/pure";

import {
  COLONY3_BUSINESS_PEOPLE,
  REFERENCE_AGENTS,
} from "../../src/testing/e2eReferenceWorkspace";
import { KIND_MEMBER_POSITION_HEAD } from "../../src/shared/constants/kinds";
import { waitForAnimations } from "../helpers/animations";
import { installMockBridge } from "../helpers/bridge";
import { COLONY3_NOW, seedColony3Activity } from "../helpers/colony3Fixture";

/**
 * Colony 3.0 proof for the clients, money and work boards. Captures the app at
 * each board's size with the Lerato Social fixture so
 * `scripts/colony3-proof-report.mjs` can lay every capture next to the design
 * reference. Not a regression gate: it writes PNGs and checks each state can
 * be reached.
 *
 * COLONY3_PROOF_DIR chooses where the captures land.
 */
const OUT =
  process.env.COLONY3_PROOF_DIR ?? "test-results/colony3-business-proof";

const OLIVE_ID = "1e1a7000-0000-4000-8000-000000000011";
const _OLIVE_WORK_ID = "b1b17000-0000-4000-8000-000000000001";
const _INVOICE_0027 = "3e3a7000-0000-4000-8000-000000000027";
const _INVOICE_0029 = "3e3a7000-0000-4000-8000-000000000029";
const _INVOICE_0030 = "3e3a7000-0000-4000-8000-000000000030";

type Rect = [x: number, y: number, width: number, height: number];
type Capture = {
  name: string;
  board: string;
  title: string;
  /** Part of the board the capture covers; the whole board when omitted. */
  refRect?: Rect;
};

/** Appends to captures.json on disk: a failed test restarts the worker. */
function recordCapture(capture: Capture) {
  const path = `${OUT}/captures.json`;
  const all: Capture[] = existsSync(path)
    ? JSON.parse(readFileSync(path, "utf8"))
    : [];
  writeFileSync(
    path,
    JSON.stringify(
      [...all.filter((entry) => entry.name !== capture.name), capture],
      null,
      2,
    ),
  );
}

test.describe.configure({ timeout: 120_000 });

const TITLES: Array<{
  pubkey: string;
  name: string;
  title: string;
  kind: "employee";
}> = [
  {
    pubkey: REFERENCE_AGENTS.mina.pubkey,
    name: "Mina",
    title: "Social Media Manager",
    kind: "employee",
  },
  {
    pubkey: COLONY3_BUSINESS_PEOPLE.noor.pubkey,
    name: "Noor",
    title: "Bookkeeper",
    kind: "employee",
  },
  {
    pubkey: REFERENCE_AGENTS.aya.pubkey,
    name: "Aya",
    title: "Business Development",
    kind: "employee",
  },
  {
    pubkey: REFERENCE_AGENTS.theo.pubkey,
    name: "Theo",
    title: "Software Engineer",
    kind: "employee",
  },
];

async function openBoard(
  page: Page,
  route: string,
  options: { activity?: boolean } = {},
) {
  mkdirSync(OUT, { recursive: true });
  page.on("pageerror", (error) => console.log("PAGEERROR", error.message));
  await page.setViewportSize({ width: 1440, height: 960 });
  await page.clock.setFixedTime(new Date(COLONY3_NOW));
  const relaySecret = generateSecretKey();
  await installMockBridge(page, {
    referenceWorkspace: true,
    colony3Sidebar: true,
    colony3Business: true,
    windowFullscreen: true,
    relayRequiresMembership: true,
    relayRole: "owner",
    relaySelf: getPublicKey(relaySecret),
    relayAgents: TITLES.map((person) => ({
      pubkey: person.pubkey,
      ownerPubkey: "a".repeat(64),
      name: person.name,
      agentType: "agent",
    })),
    companyMemberPositionEvents: TITLES.map((person) =>
      finalizeEvent(
        {
          kind: KIND_MEMBER_POSITION_HEAD,
          created_at: Math.floor(Date.now() / 1000),
          tags: [["d", `company:member:${person.pubkey}`]],
          content: JSON.stringify({
            schemaVersion: 1,
            pubkey: person.pubkey,
            title: person.title,
            kind: person.kind,
            status: "active",
            sourceActionEventId: "b".repeat(64),
            updatedAt: "2026-10-01T09:00:00.000Z",
          }),
        },
        relaySecret,
      ),
    ),
  });
  await page.goto(route);
  if (options.activity !== false) await seedColony3Activity(page);
  await expect.soft(page.getByTestId("app-sidebar")).toBeVisible();
  await page.waitForTimeout(1200);
  await waitForAnimations(page);
}

async function shot(page: Page, capture: Capture, target?: Locator) {
  await waitForAnimations(page);
  const path = `${OUT}/${capture.name}.png`;
  if (target) {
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
    await page.screenshot({
      animations: "disabled",
      clip: { x: 0, y: 0, width: 1440, height: 960 },
      path,
    });
  }
  recordCapture(capture);
}

test("Clients board", async ({ page }) => {
  await openBoard(page, "/#/clients");
  await expect
    .soft(page.getByRole("table", { name: "Clients" }))
    .toContainText("Northline Interiors");
  await shot(page, { name: "Clients", board: "Clients", title: "Clients" });
});

test("ClientDetail board", async ({ page }) => {
  await openBoard(page, `/#/clients/${OLIVE_ID}`);
  await expect
    .soft(page.getByRole("heading", { name: "The Olive House" }))
    .toBeVisible();
  await expect.soft(page.getByText("Working on this client")).toBeVisible();
  // The shared work names who is on it; the page shows "AI employee", not a
  // job title, for an agent.
  await expect.soft(page.getByText("Mina · AI employee").first()).toBeVisible();
  await shot(page, {
    name: "ClientDetail",
    board: "ClientDetail",
    title: "Client",
  });
});

test("BusinessStates board", async ({ page }) => {
  mkdirSync(OUT, { recursive: true });
  await page.setViewportSize({ width: 1440, height: 960 });
  await installMockBridge(page, {});
  await page.addInitScript(() => {
    const config = (window as unknown as { __BUZZ_E2E__?: object })
      .__BUZZ_E2E__;
    (window as unknown as { __BUZZ_E2E__: object }).__BUZZ_E2E__ = {
      ...config,
      showcase: "colony3-business-states",
    };
  });
  await page.goto("/");
  const board = page.getByTestId("colony3-business-states");
  await expect.soft(board).toBeVisible();
  await shot(
    page,
    {
      name: "BusinessStates",
      board: "BusinessStates",
      refRect: [280, 65, 1160, 895],
      title: "Business records states (the page area)",
    },
    board,
  );
});
