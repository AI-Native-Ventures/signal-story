import { expect, test, type Locator, type Page } from "@playwright/test";
import path from "node:path";

import {
  installWhatsAppMockBridge,
  type WhatsAppMockActor,
} from "../helpers/whatsappOutreach";
import { waitForAnimations } from "../helpers/animations";

const BULK_COUNT = 900;
/** The first bulk contact: it sits in the first cards of the Contacted column. */
const BULK_WA_ID = "2779000000";
/** A round trip to the relay, as the owner's laptop sees it. */
const RELAY_MS = Number(process.env.PIPELINE_RELAY_MS ?? 300);

type MoveWindow = Window & {
  __BUZZ_E2E_WHATSAPP_STATE__?: {
    commands: Array<{ kind: number; body: Record<string, unknown> }>;
  };
};

async function installLogoPreview(page: Page) {
  await page.route("https://img.logo.dev/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#3d664b"/></svg>',
    }),
  );
}

async function openPipeline(page: Page, actor: WhatsAppMockActor) {
  await installWhatsAppMockBridge(page, "light", actor);
  await installLogoPreview(page);
  await page.setViewportSize({ width: 1800, height: 900 });
  await page.goto("/", { waitUntil: "domcontentloaded" });
  await expect(page.getByTestId("home-inbox")).toBeVisible();
  await page.getByTestId("channel-Outreach").click();
  await expect(page.getByTestId("outreach-desk-needs-you")).toBeVisible();
  await page.getByTestId("channel-view-tab-pipeline").click();
  await expect(page.getByTestId("outreach-desk-pipeline")).toBeVisible();
}

function column(page: Page, stage: string) {
  return page.locator(`.c3wa-pipeline-column[data-stage="${stage}"]`);
}

function card(page: Page, stage: string, waId: string) {
  return column(page, stage).getByTestId(`outreach-pipeline-card-${waId}`);
}

function notContactedCard(page: Page, leadId: string) {
  return column(page, "not_contacted").getByTestId(
    `outreach-not-contacted-card-${leadId}`,
  );
}

/**
 * Drops a card on a column the way the browser does (dragstart, dragenter, dragover, drop with
 * one DataTransfer) and answers how long the card took to show in the new column, from the drop
 * to the next painted frame. `null` when it never showed within the wait.
 */
async function dropAndTime(
  page: Page,
  waId: string,
  toStage: string,
  waitMs: number,
): Promise<number | null> {
  return page.evaluate(
    ({ id, stage, wait }) =>
      new Promise<number | null>((resolve) => {
        const source = document.querySelector(
          `.c3wa-pipeline-columns [data-testid="outreach-pipeline-card-${id}"]`,
        );
        const target = document.querySelector(
          `.c3wa-pipeline-column[data-stage="${stage}"]`,
        );
        if (!source || !target) {
          resolve(null);
          return;
        }
        const transfer = new DataTransfer();
        const fire = (node: Element, type: string) =>
          node.dispatchEvent(
            new DragEvent(type, {
              bubbles: true,
              cancelable: true,
              dataTransfer: transfer,
            }),
          );
        fire(source, "dragstart");
        fire(target, "dragenter");
        fire(target, "dragover");
        const selector = `[data-testid="outreach-pipeline-card-${id}"]`;
        const started = performance.now();
        const timer = window.setTimeout(() => {
          observer.disconnect();
          resolve(null);
        }, wait);
        const observer = new MutationObserver(() => {
          if (!target.querySelector(selector)) return;
          observer.disconnect();
          window.clearTimeout(timer);
          requestAnimationFrame(() =>
            requestAnimationFrame(() => resolve(performance.now() - started)),
          );
        });
        observer.observe(target, { childList: true, subtree: true });
        fire(target, "drop");
        fire(source, "dragend");
      }),
    { id: waId, stage: toStage, wait: waitMs },
  );
}

function updatesFor(page: Page, waId: string) {
  return page.evaluate(
    (id) =>
      (window as MoveWindow).__BUZZ_E2E_WHATSAPP_STATE__?.commands
        .filter(({ kind, body }) => kind === 47052 && body.waId === id)
        .map(({ body }) => body) ?? [],
    waId,
  );
}

async function proofShot(page: Page, target: Locator, name: string) {
  const directory = process.env.DESIGN_PROOF_DIR;
  if (!directory) return;
  await waitForAnimations(page);
  await target.screenshot({ path: path.join(directory, name) });
}

test.describe("Pipeline drag", () => {
  test("shows the counted Not contacted column as a read-only first stage", async ({
    page,
  }) => {
    await openPipeline(page, {
      notContactedLeads: [
        {
          leadId: "e2e-not-contacted-lead",
          businessName: "Cedar Lane Studio",
          phone: "+27821234567",
          listNames: ["Winter follow-ups"],
        },
      ],
    });
    const target = column(page, "not_contacted");
    await expect(target).toBeVisible({ timeout: 30_000 });
    await expect(page.locator(".c3wa-pipeline-column").first()).toHaveAttribute(
      "data-stage",
      "not_contacted",
    );
    await expect(target.getByTestId("outreach-not-contacted-count")).toHaveText(
      "1",
    );

    const lead = notContactedCard(page, "e2e-not-contacted-lead");
    await expect(lead.locator("h3")).toHaveText("Cedar Lane Studio");
    await expect(lead).toContainText("82 123 4567");
    await expect(lead).toContainText("Lists: Winter follow-ups");
    await expect(lead.locator(".business-logo-fallback")).toBeVisible();
    await expect(lead.getByRole("button", { name: "Open lead" })).toBeVisible();
    await expect(lead).toHaveAttribute("draggable", "false");

    await page.evaluate((id) => {
      const target = document.querySelector(
        '.c3wa-pipeline-column[data-stage="not_contacted"]',
      );
      const source = document.querySelector(
        `[data-testid="outreach-not-contacted-card-${id}"]`,
      );
      const transfer = new DataTransfer();
      const events: Array<[Element | null, string]> = [
        [source, "dragstart"],
        [target, "dragenter"],
        [target, "dragover"],
        [target, "drop"],
        [source, "dragend"],
      ];
      for (const [node, type] of events) {
        node?.dispatchEvent(
          new DragEvent(type, {
            bubbles: true,
            cancelable: true,
            dataTransfer: transfer,
          }),
        );
      }
    }, "e2e-not-contacted-lead");
    await expect(target).not.toHaveAttribute("data-drop-target", "true");
    await expect(lead).toBeVisible();
  });

  test("hides Not contacted when the relay does not support its query", async ({
    page,
  }) => {
    await openPipeline(page, { notContactedUnsupported: true });
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            (
              window as Window & {
                __BUZZ_E2E_WHATSAPP_STATE__?: {
                  notContactedCalls?: number;
                };
              }
            ).__BUZZ_E2E_WHATSAPP_STATE__?.notContactedCalls ?? 0,
        ),
      )
      .toBeGreaterThan(0);
    await expect(
      page.getByTestId("outreach-pipeline-not-contacted"),
    ).toHaveCount(0);
    await expect(column(page, "queued")).toBeVisible();
  });

  test("a dropped card moves at once, before the relay answers", async ({
    page,
  }) => {
    await openPipeline(page, {
      deskFixture: true,
      bulkContacted: BULK_COUNT,
      relayLatencyMs: RELAY_MS,
    });
    await expect(card(page, "contacted", BULK_WA_ID)).toBeVisible({
      timeout: 30_000,
    });
    // The relay takes RELAY_MS per call. A card that waits for the answer, and then for the
    // list to load again, cannot show in the new column inside half of one round trip.
    const took = await dropAndTime(page, BULK_WA_ID, "replied", 10_000);
    test.info().annotations.push({
      type: "drop-to-move-ms",
      description: String(took === null ? "never" : Math.round(took)),
    });
    console.log(
      `DROP_TO_MOVE_MS=${took === null ? "never" : Math.round(took)}`,
    );
    expect(took).not.toBeNull();
    expect(took as number).toBeLessThan(Math.max(RELAY_MS / 2, 100));
    await expect(card(page, "replied", BULK_WA_ID)).toBeVisible();
    await expect(card(page, "contacted", BULK_WA_ID)).toHaveCount(0);
    // The relay still gets exactly one request, and the move stays after it answers.
    await expect
      .poll(async () => await updatesFor(page, BULK_WA_ID))
      .toEqual([{ v: 1, waId: BULK_WA_ID, stage: "replied" }]);
    await page.waitForTimeout(RELAY_MS * 4);
    await expect(card(page, "replied", BULK_WA_ID)).toBeVisible();
  });

  test("a move the relay refuses puts the card back with one line", async ({
    page,
  }) => {
    await openPipeline(page, {
      deskFixture: true,
      bulkContacted: 60,
      relayLatencyMs: 100,
      rejectContactMoves: "The relay refused this move.",
    });
    await expect(card(page, "contacted", BULK_WA_ID)).toBeVisible({
      timeout: 30_000,
    });
    const took = await dropAndTime(page, BULK_WA_ID, "replied", 5_000);
    expect(took).not.toBeNull();
    // The card went to the new column at once, then came back when the relay said no.
    await expect(page.getByRole("alert").first()).toContainText(
      "The relay refused this move.",
    );
    await expect(card(page, "contacted", BULK_WA_ID)).toBeVisible();
    await expect(card(page, "replied", BULK_WA_ID)).toHaveCount(0);
    await expect(page.getByRole("alert")).toHaveCount(1);
  });

  test("the keyboard path moves a card the same way", async ({ page }) => {
    await openPipeline(page, {
      deskFixture: true,
      bulkContacted: 60,
      relayLatencyMs: RELAY_MS,
    });
    const source = card(page, "contacted", BULK_WA_ID);
    await expect(source).toBeVisible({ timeout: 30_000 });
    const trigger = source.getByTestId(`outreach-move-${BULK_WA_ID}`);
    await trigger.focus();
    await expect(trigger).toBeFocused();
    await page.keyboard.press("Enter");
    await page.getByRole("menuitem", { name: "Replied" }).click();
    // Inside half a round trip: it does not wait for the relay.
    await expect(card(page, "replied", BULK_WA_ID)).toBeVisible({
      timeout: RELAY_MS / 2,
    });
    await expect
      .poll(async () => await updatesFor(page, BULK_WA_ID))
      .toEqual([{ v: 1, waId: BULK_WA_ID, stage: "replied" }]);
  });

  test("the column under the card lights up while dragging", async ({
    page,
  }) => {
    await openPipeline(page, { deskFixture: true, bulkContacted: 60 });
    const source = card(page, "contacted", BULK_WA_ID);
    await expect(source).toBeVisible({ timeout: 30_000 });
    const target = column(page, "replied");
    await expect(target).not.toHaveAttribute("data-drop-target", "true");
    await page.evaluate((id) => {
      const transfer = new DataTransfer();
      const node = document.querySelector(
        `.c3wa-pipeline-columns [data-testid="outreach-pipeline-card-${id}"]`,
      );
      const stage = document.querySelector(
        '.c3wa-pipeline-column[data-stage="replied"]',
      );
      const fire = (element: Element | null, type: string) =>
        element?.dispatchEvent(
          new DragEvent(type, {
            bubbles: true,
            cancelable: true,
            dataTransfer: transfer,
          }),
        );
      fire(node, "dragstart");
      fire(stage, "dragenter");
      fire(stage, "dragover");
    }, BULK_WA_ID);
    await expect(target).toHaveAttribute("data-drop-target", "true");
    await expect(source).toHaveClass(/is-dragging/u);
    await proofShot(
      page,
      page.getByRole("region", { name: "WhatsApp pipeline stages" }),
      "02-drop-target-highlight.png",
    );
    // Dropping, or the drag ending elsewhere, clears it.
    await page.evaluate(() => {
      const transfer = new DataTransfer();
      const node = document.querySelector(".c3wa-pipeline-card.is-dragging");
      node?.dispatchEvent(
        new DragEvent("dragend", {
          bubbles: true,
          cancelable: true,
          dataTransfer: transfer,
        }),
      );
    });
    await expect(target).not.toHaveAttribute("data-drop-target", "true");
    await expect(source).not.toHaveClass(/is-dragging/u);
  });
});
