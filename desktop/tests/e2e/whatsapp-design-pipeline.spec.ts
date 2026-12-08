import { expect, test, type Locator, type Page } from "@playwright/test";
import path from "node:path";

import {
  CORNER_COTTAGE_WA_ID,
  DESIGNING_WA_ID,
  E2E_BRAND_HEAD_NAME,
  E2E_BRAND_HEAD_PUBKEY,
  E2E_CANVAS_URL,
  E2E_CODEX_AGENT_NAME,
  E2E_DESIGNER_NAME,
  E2E_DESIGNER_PUBKEY,
  E2E_OTHER_DESIGNER_NAME,
  E2E_OTHER_DESIGNER_PUBKEY,
  E2E_SITE_URL,
  FAILED_DESIGN_WA_ID,
  HOST_FAILED_DESIGN_WA_ID,
  HOSTING_DESIGN_WA_ID,
  ONLINE_DESIGN_WA_ID,
  OUTREACH_CHANNEL_ID,
  READY_DESIGN_WA_ID,
  SHOWN_DESIGN_WA_ID,
  WAITING_DESIGN_WA_ID,
  installWhatsAppMockBridge,
  gotoWhatsAppScreen,
} from "../helpers/whatsappOutreach";
import { waitForAnimations } from "../helpers/animations";

const PLANE_TREE_WA_ID = "27821237135";

type WhatsAppEventWindow = Window & {
  __BUZZ_E2E_WHATSAPP_STATE__?: {
    commands: Array<{ kind: number; body: Record<string, unknown> }>;
    contacts: Array<{ waId: string; stage: string }>;
  };
};

async function installLogoPreview(page: Page) {
  await page.route("https://img.logo.dev/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#3d664b"/><path d="M14 42h36v5H14zm4-7 14-18 14 18z" fill="#f5f2e7"/></svg>',
    }),
  );
}

async function openOutreach(page: Page) {
  await page.goto("/", { waitUntil: "domcontentloaded" });
  await expect(page.getByTestId("home-inbox")).toBeVisible();
  await page.getByTestId("channel-Outreach").click();
  await expect(page.getByTestId("chat-title")).toHaveText("Outreach");
  await expect(page.getByTestId("outreach-desk-needs-you")).toBeVisible();
}

async function openPipeline(page: Page) {
  await page.getByTestId("channel-view-tab-pipeline").click();
  await expect(page.getByTestId("outreach-desk-pipeline")).toBeVisible();
}

/** The requests sent for one lead, in order. */
function updatesFor(page: Page, waId: string) {
  return page.evaluate(
    (id) =>
      (window as WhatsAppEventWindow).__BUZZ_E2E_WHATSAPP_STATE__?.commands
        .filter(({ kind, body }) => kind === 47052 && body.waId === id)
        .map(({ body }) => body) ?? [],
    waId,
  );
}

/** How many times the app asked to add an agent to a channel. */
function memberAdds(page: Page) {
  return page.evaluate(
    () =>
      (
        (window as Window & { __BUZZ_E2E_COMMANDS__?: string[] })
          .__BUZZ_E2E_COMMANDS__ ?? []
      ).filter((name) => name === "add_channel_members").length,
  );
}

function column(page: Page, stage: string) {
  return page.locator(`.c3wa-pipeline-column[data-stage="${stage}"]`);
}

function pipelineCard(page: Page, stage: string, waId: string) {
  return column(page, stage).getByTestId(`outreach-pipeline-card-${waId}`);
}

/** Proof screenshots are scoped to one element. Only taken when a folder is given. */
async function proofShot(page: Page, target: Locator, name: string) {
  const directory = process.env.DESIGN_PROOF_DIR;
  if (!directory) return;
  await waitForAnimations(page);
  await target.screenshot({ path: path.join(directory, name) });
}

async function openCardMenu(card: Locator, waId: string) {
  // The card menu only shows on hover or focus, so it is opened with the keyboard.
  const menu = card.getByTestId(`outreach-move-${waId}`);
  await menu.focus();
  await expect(menu).toBeFocused();
  await menu.page().keyboard.press("Enter");
}

test.describe("Design pipeline", () => {
  test("four design columns follow Wants a call and no thanks reads Declined", async ({
    page,
  }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      designFixture: "core",
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 3000, height: 900 });
    await openOutreach(page);
    await openPipeline(page);

    // Ladder order, SPEC R1.
    await expect(column(page, "queued")).toBeVisible({ timeout: 15_000 });
    const stages = await page
      .locator(".c3wa-pipeline-columns > .c3wa-pipeline-column")
      .evaluateAll((nodes) =>
        nodes.map((node) => node.getAttribute("data-stage")),
      );
    expect(stages).toEqual([
      "queued",
      "contacted",
      "replied",
      "wants_call",
      "approved_for_design",
      "design_ready",
      "ready_to_show",
      "shown",
      "ready_to_call",
      "call_booked",
      "quote_sent",
      "client",
    ]);
    for (const [stage, heading, waId] of [
      ["approved_for_design", "Approved for Design", WAITING_DESIGN_WA_ID],
      ["design_ready", "Design Ready", READY_DESIGN_WA_ID],
      ["ready_to_show", "Ready to Show", ONLINE_DESIGN_WA_ID],
      ["shown", "Shown", SHOWN_DESIGN_WA_ID],
    ] as const) {
      await expect(
        column(page, stage).getByRole("heading", { name: heading }),
      ).toBeVisible();
      await expect(pipelineCard(page, stage, waId)).toBeVisible();
    }
    await proofShot(
      page,
      page.getByRole("region", { name: "WhatsApp pipeline stages" }),
      "01-pipeline-design-columns.png",
    );

    // The relay value is `no_thanks`; the person reads Declined.
    const piles = page.locator(".c3wa-pipeline-closed-piles");
    await expect(piles).toContainText("Declined");
    await expect(piles).not.toContainText("No thanks");
    const cornerCard = pipelineCard(page, "wants_call", CORNER_COTTAGE_WA_ID);
    await openCardMenu(cornerCard, CORNER_COTTAGE_WA_ID);
    await expect(
      page.getByRole("menuitem", { name: "Declined" }),
    ).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "No thanks" })).toHaveCount(
      0,
    );
  });

  test("moving a lead to Approved for Design sends the stage and the brief in one request", async ({
    page,
  }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      designFixture: "core",
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openOutreach(page);
    await openPipeline(page);

    const card = pipelineCard(page, "wants_call", CORNER_COTTAGE_WA_ID);
    await openCardMenu(card, CORNER_COTTAGE_WA_ID);
    await page.getByRole("menuitem", { name: "Approved for Design" }).click();
    const dialog = page.getByTestId("whatsapp-design-brief-dialog");
    await expect(
      dialog.getByRole("heading", { name: "Approved for Design" }),
    ).toBeVisible();
    // Nothing moved yet: the stage waits for the form.
    expect(await updatesFor(page, CORNER_COTTAGE_WA_ID)).toEqual([]);

    // The designer is required.
    await dialog.getByRole("button", { name: "Approve for design" }).click();
    await expect(dialog.getByRole("alert")).toContainText(
      "Pick who designs it",
    );
    expect(await updatesFor(page, CORNER_COTTAGE_WA_ID)).toEqual([]);
    // Only agents are offered.
    const designer = dialog.getByLabel("Designer");
    await expect(designer.locator("option")).toHaveText([
      "Pick a designer",
      E2E_DESIGNER_NAME,
      E2E_OTHER_DESIGNER_NAME,
    ]);
    await designer.selectOption({ label: E2E_DESIGNER_NAME });
    await expect(dialog.getByRole("alert")).toHaveCount(0);

    await dialog
      .getByLabel("What you found")
      .fill("No website.\nBusy Facebook page.");
    await dialog
      .getByLabel("Link 1", { exact: true })
      .fill("facebook.com/cornercottage");
    await dialog.getByRole("button", { name: "Add a link" }).click();
    // Leaving the field shows the address the way it will be sent.
    await expect(dialog.getByLabel("Link 1", { exact: true })).toHaveValue(
      "https://facebook.com/cornercottage",
    );
    await dialog.getByLabel("Link 2", { exact: true }).fill("my page");
    await dialog.getByRole("button", { name: "Approve for design" }).click();
    await expect(dialog.getByRole("alert")).toContainText(
      "is not a full web address",
    );
    expect(await updatesFor(page, CORNER_COTTAGE_WA_ID)).toEqual([]);
    await dialog
      .getByLabel("Link 2", { exact: true })
      .fill("https://instagram.com/cornercottage");
    await proofShot(page, dialog, "02-approved-for-design-form.png");
    // The keyboard path: Enter in a link field saves the form.
    await dialog.getByLabel("Link 2", { exact: true }).press("Enter");
    await expect(dialog).toBeHidden();

    // One request carried the stage and the whole brief.
    expect(await updatesFor(page, CORNER_COTTAGE_WA_ID)).toEqual([
      {
        v: 1,
        waId: CORNER_COTTAGE_WA_ID,
        stage: "approved_for_design",
        designBrief: {
          note: "No website.\nBusy Facebook page.",
          links: [
            "https://facebook.com/cornercottage",
            "https://instagram.com/cornercottage",
          ],
          designer: E2E_DESIGNER_PUBKEY,
        },
      },
    ]);
    const moved = pipelineCard(
      page,
      "approved_for_design",
      CORNER_COTTAGE_WA_ID,
    );
    await expect(moved).toContainText(`Waiting for ${E2E_DESIGNER_NAME}`);

    // The next lead starts on the designer picked last, in this community.
    const planeTree = page
      .locator(".c3wa-pipeline-columns")
      .getByTestId(`outreach-pipeline-card-${PLANE_TREE_WA_ID}`);
    await openCardMenu(planeTree, PLANE_TREE_WA_ID);
    await page.getByRole("menuitem", { name: "Approved for Design" }).click();
    await expect(
      dialog.getByTestId("whatsapp-design-brief-designer-line"),
    ).toContainText(`Designer: ${E2E_DESIGNER_NAME}`);
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toBeHidden();
    expect(await updatesFor(page, PLANE_TREE_WA_ID)).toEqual([]);
  });

  test("the form starts on the Head of Brand and adds it to Outreach when saving", async ({
    page,
  }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      designFixture: "core",
      designAgents: true,
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openOutreach(page);
    await openPipeline(page);
    const card = pipelineCard(page, "wants_call", CORNER_COTTAGE_WA_ID);
    await openCardMenu(card, CORNER_COTTAGE_WA_ID);
    await page.getByRole("menuitem", { name: "Approved for Design" }).click();
    const dialog = page.getByTestId("whatsapp-design-brief-dialog");
    // Nothing to pick and nothing to set up: the Head of Brand is already the designer.
    const line = dialog.getByTestId("whatsapp-design-brief-designer-line");
    await expect(line).toContainText(`Designer: ${E2E_BRAND_HEAD_NAME}`, {
      timeout: 15_000,
    });
    await expect(dialog).toContainText(
      "It will be added to Outreach when you save.",
    );
    await expect(dialog.getByRole("combobox")).toHaveCount(0);
    await proofShot(page, dialog, "01-form-designer-head-of-brand.png");

    // Change opens the picker with every company agent, Outreach members marked.
    await dialog.getByRole("button", { name: "Change designer" }).click();
    const picker = dialog.getByLabel("Designer", { exact: true });
    await expect(picker.locator("optgroup")).toHaveCount(2);
    await expect(picker.locator("option")).toHaveText([
      "Pick a designer",
      E2E_OTHER_DESIGNER_NAME,
      E2E_BRAND_HEAD_NAME,
      E2E_CODEX_AGENT_NAME,
    ]);
    await picker.selectOption({ label: E2E_CODEX_AGENT_NAME });
    await expect(dialog).toContainText(
      "This agent does not run Claude, so it cannot make a design.",
    );
    await expect(
      dialog.getByTestId("whatsapp-design-brief-designer-line"),
    ).toContainText(`Designer: ${E2E_CODEX_AGENT_NAME}`);
    await dialog.getByRole("button", { name: "Change designer" }).click();
    await dialog
      .getByLabel("Designer", { exact: true })
      .selectOption({ label: E2E_BRAND_HEAD_NAME });

    // Nobody is in Outreach for this agent yet: saving adds it first, then moves the lead.
    const addedBefore = await memberAdds(page);
    expect(addedBefore).toBe(0);
    await dialog.getByRole("button", { name: "Approve for design" }).click();
    await expect(dialog).toBeHidden();
    expect(await memberAdds(page)).toBe(1);
    expect(await updatesFor(page, CORNER_COTTAGE_WA_ID)).toEqual([
      {
        v: 1,
        waId: CORNER_COTTAGE_WA_ID,
        stage: "approved_for_design",
        designBrief: {
          note: null,
          links: [],
          designer: E2E_BRAND_HEAD_PUBKEY,
        },
      },
    ]);
    await expect(
      pipelineCard(page, "approved_for_design", CORNER_COTTAGE_WA_ID),
    ).toContainText(`Waiting for ${E2E_BRAND_HEAD_NAME}`);
  });

  test("an agent already in Outreach is not added again", async ({ page }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      designAgents: true,
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openOutreach(page);
    await openPipeline(page);
    const card = pipelineCard(page, "wants_call", CORNER_COTTAGE_WA_ID);
    await openCardMenu(card, CORNER_COTTAGE_WA_ID);
    await page.getByRole("menuitem", { name: "Approved for Design" }).click();
    const dialog = page.getByTestId("whatsapp-design-brief-dialog");
    await expect(
      dialog.getByTestId("whatsapp-design-brief-designer-line"),
    ).toContainText(E2E_BRAND_HEAD_NAME, { timeout: 15_000 });
    await dialog.getByRole("button", { name: "Change designer" }).click();
    await dialog
      .getByLabel("Designer", { exact: true })
      .selectOption({ label: E2E_OTHER_DESIGNER_NAME });
    await expect(dialog).not.toContainText("will be added to Outreach");
    await dialog.getByRole("button", { name: "Approve for design" }).click();
    await expect(dialog).toBeHidden();
    expect(await memberAdds(page)).toBe(0);
    expect((await updatesFor(page, CORNER_COTTAGE_WA_ID))[0]).toMatchObject({
      designBrief: { designer: E2E_OTHER_DESIGNER_PUBKEY },
    });
  });

  test("the form says so when no agent is in Outreach", async ({ page }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      noDesigners: true,
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openOutreach(page);
    await openPipeline(page);
    const card = pipelineCard(page, "wants_call", CORNER_COTTAGE_WA_ID);
    await openCardMenu(card, CORNER_COTTAGE_WA_ID);
    await page.getByRole("menuitem", { name: "Approved for Design" }).click();
    const dialog = page.getByTestId("whatsapp-design-brief-dialog");
    await expect(dialog).toContainText("Hire an agent to design");
    await expect(
      dialog.getByRole("button", { name: "Approve for design" }),
    ).toBeDisabled();
    expect(await updatesFor(page, CORNER_COTTAGE_WA_ID)).toEqual([]);
  });

  test("every status of the flow reads on its card and offers the right action", async ({
    page,
  }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      designFixture: "all",
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openOutreach(page);
    await openPipeline(page);

    const waiting = pipelineCard(
      page,
      "approved_for_design",
      WAITING_DESIGN_WA_ID,
    );
    await expect(waiting).toContainText(`Waiting for ${E2E_DESIGNER_NAME}`);
    await expect(
      waiting.getByRole("button", { name: /Approve|Redo|Try/u }),
    ).toHaveCount(0);
    await expect(
      pipelineCard(page, "approved_for_design", DESIGNING_WA_ID),
    ).toContainText(`${E2E_DESIGNER_NAME} is designing`);

    // A design that failed says why and re-sends the same brief.
    const failed = pipelineCard(
      page,
      "approved_for_design",
      FAILED_DESIGN_WA_ID,
    );
    await expect(failed).toContainText("Failed: Design was not available");
    await proofShot(page, failed, "04-design-failed-try-again.png");
    await failed.getByRole("button", { name: /^Try again/u }).click();
    await expect
      .poll(async () => (await updatesFor(page, FAILED_DESIGN_WA_ID)).length)
      .toBe(1);
    expect((await updatesFor(page, FAILED_DESIGN_WA_ID))[0]).toEqual({
      v: 1,
      waId: FAILED_DESIGN_WA_ID,
      stage: "approved_for_design",
      designBrief: {
        note: "No website. Busy Facebook page, 4.8 stars on Google.",
        links: ["https://facebook.com/redfernguesthouse"],
        designer: E2E_DESIGNER_PUBKEY,
      },
    });
    await expect(
      pipelineCard(page, "approved_for_design", FAILED_DESIGN_WA_ID),
    ).toContainText(`Waiting for ${E2E_DESIGNER_NAME}`);

    // A design that is ready: open it, approve it, or redo it.
    const ready = pipelineCard(page, "design_ready", READY_DESIGN_WA_ID);
    await expect(
      ready.getByRole("link", { name: /^Open design/u }),
    ).toHaveAttribute("href", E2E_CANVAS_URL);
    await expect(
      ready.getByRole("button", { name: /^Approve/u }),
    ).toBeVisible();
    await expect(ready.getByRole("button", { name: /^Redo/u })).toBeVisible();
    await proofShot(page, ready, "03-design-ready-open-approve.png");

    // Redo opens the form on the stored brief and sends a new request.
    await ready.getByRole("button", { name: /^Redo/u }).click();
    const dialog = page.getByTestId("whatsapp-design-brief-dialog");
    await expect(
      dialog.getByRole("heading", { name: "Redo design" }),
    ).toBeVisible();
    await expect(
      dialog.getByTestId("whatsapp-design-brief-designer-line"),
    ).toContainText(`Designer: ${E2E_DESIGNER_NAME}`);
    await expect(dialog.getByLabel("What you found")).toHaveValue(
      "No website. Busy Facebook page, 4.8 stars on Google.",
    );
    await dialog
      .getByLabel("What you found")
      .fill("Add the booking page first.");
    await dialog.getByRole("button", { name: "Redo design" }).click();
    await expect(dialog).toBeHidden();
    expect((await updatesFor(page, READY_DESIGN_WA_ID)).at(-1)).toEqual({
      v: 1,
      waId: READY_DESIGN_WA_ID,
      stage: "approved_for_design",
      designBrief: {
        note: "Add the booking page first.",
        links: ["https://facebook.com/redfernguesthouse"],
        designer: E2E_DESIGNER_PUBKEY,
      },
    });
    await expect(
      pipelineCard(page, "approved_for_design", READY_DESIGN_WA_ID),
    ).toContainText(`Waiting for ${E2E_DESIGNER_NAME}`);

    // Hosting: going online, or failed with the way out.
    const hosting = pipelineCard(page, "design_ready", HOSTING_DESIGN_WA_ID);
    await expect(hosting).toContainText("Putting it online");
    await expect(
      hosting.getByRole("button", { name: /^Approve/u }),
    ).toHaveCount(0);
    const hostFailed = pipelineCard(
      page,
      "design_ready",
      HOST_FAILED_DESIGN_WA_ID,
    );
    await expect(hostFailed).toContainText("Failed: Site name is taken");
    await hostFailed.getByRole("button", { name: /^Try again/u }).click();
    await expect
      .poll(async () =>
        (await updatesFor(page, HOST_FAILED_DESIGN_WA_ID)).at(-1),
      )
      .toEqual({
        v: 1,
        waId: HOST_FAILED_DESIGN_WA_ID,
        designApprove: true,
      });
    await expect(
      pipelineCard(page, "design_ready", HOST_FAILED_DESIGN_WA_ID),
    ).toContainText("Putting it online");

    // Online: the site opens from the card.
    await expect(
      pipelineCard(page, "ready_to_show", ONLINE_DESIGN_WA_ID).getByRole(
        "link",
        {
          name: /^Open site/u,
        },
      ),
    ).toHaveAttribute("href", E2E_SITE_URL);
    await expect(
      pipelineCard(page, "shown", SHOWN_DESIGN_WA_ID).getByRole("link", {
        name: /^Open site/u,
      }),
    ).toBeVisible();
  });

  test("approving a design sends one command and starts the hosting line", async ({
    page,
  }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      designFixture: "core",
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openOutreach(page);
    await openPipeline(page);
    const ready = pipelineCard(page, "design_ready", READY_DESIGN_WA_ID);
    await ready.getByRole("button", { name: /^Approve/u }).click();
    await expect
      .poll(async () => await updatesFor(page, READY_DESIGN_WA_ID))
      .toEqual([{ v: 1, waId: READY_DESIGN_WA_ID, designApprove: true }]);
    const hosting = pipelineCard(page, "design_ready", READY_DESIGN_WA_ID);
    await expect(hosting).toContainText("Putting it online");
    await expect(
      hosting.getByRole("button", { name: /^Approve/u }),
    ).toHaveCount(0);
  });

  test("only owners and admins can approve a design", async ({ page }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      designFixture: "core",
      relayRole: "member",
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openOutreach(page);
    await openPipeline(page);
    const ready = pipelineCard(page, "design_ready", READY_DESIGN_WA_ID);
    await expect(
      ready.getByRole("link", { name: /^Open design/u }),
    ).toBeVisible();
    await expect(ready.getByRole("button", { name: /^Redo/u })).toBeVisible();
    await expect(ready.getByRole("button", { name: /^Approve/u })).toHaveCount(
      0,
    );
  });

  test("the contact record shows the design and Needs you lists what waits for the owner", async ({
    page,
  }) => {
    await installWhatsAppMockBridge(page, "light", {
      deskFixture: true,
      designFixture: "all",
    });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openOutreach(page);

    // Needs you: a design to approve first, then the failures.
    const needs = page.getByTestId("outreach-desk-needs-you");
    const sections = needs.locator(".c3wa-desk-needs-section");
    await expect(sections.nth(0)).toHaveAttribute(
      "data-testid",
      "outreach-needs-design-ready",
    );
    await expect(sections.nth(1)).toHaveAttribute(
      "data-testid",
      "outreach-needs-design-failed",
    );
    const readyCard = page
      .getByTestId("outreach-needs-design-ready")
      .getByTestId(`outreach-needs-contact-${READY_DESIGN_WA_ID}`);
    await expect(readyCard).toContainText("Richmond Avenue B&B");
    await expect(readyCard).toContainText("Design Ready");
    const failed = page.getByTestId("outreach-needs-design-failed");
    await expect(
      failed.getByTestId(`outreach-needs-contact-${FAILED_DESIGN_WA_ID}`),
    ).toContainText("Failed: Design was not available");
    await expect(
      failed.getByTestId(`outreach-needs-contact-${HOST_FAILED_DESIGN_WA_ID}`),
    ).toContainText("Failed: Site name is taken");
    // Being designed, being hosted and online need nobody.
    for (const waId of [
      WAITING_DESIGN_WA_ID,
      DESIGNING_WA_ID,
      HOSTING_DESIGN_WA_ID,
      ONLINE_DESIGN_WA_ID,
      SHOWN_DESIGN_WA_ID,
    ]) {
      await expect(
        needs.getByTestId(`outreach-needs-contact-${waId}`),
      ).toHaveCount(0);
    }

    // Approving from Needs you takes the row away.
    await readyCard.getByRole("button", { name: /^Approve/u }).click();
    await expect(page.getByTestId("outreach-needs-design-ready")).toHaveCount(
      0,
    );
    expect((await updatesFor(page, READY_DESIGN_WA_ID)).at(-1)).toEqual({
      v: 1,
      waId: READY_DESIGN_WA_ID,
      designApprove: true,
    });

    // The contact record: note, links, designer, design link and status.
    await failed
      .getByTestId(`outreach-needs-contact-${FAILED_DESIGN_WA_ID}`)
      .getByRole("button", { name: "Open chat" })
      .click();
    const record = page.getByTestId("whatsapp-record-design");
    await expect(record).toContainText("Design");
    await expect(record).toContainText(`Designer: ${E2E_DESIGNER_NAME}`);
    await expect(record).toContainText("Failed: Design was not available");
    await expect(record).toContainText("No website. Busy Facebook page");
    await expect(
      record.getByRole("link", { name: /facebook\.com\/redfernguesthouse/u }),
    ).toHaveAttribute("href", "https://facebook.com/redfernguesthouse");
    await expect(
      record.getByRole("button", { name: /^Try again/u }),
    ).toBeVisible();

    // A lead with a design to open shows its link on the record.
    await page.getByTestId("channel-view-tab-pipeline").click();
    await pipelineCard(page, "ready_to_show", ONLINE_DESIGN_WA_ID)
      .getByRole("button", { name: "Open chat" })
      .click();
    const onlineRecord = page.getByTestId("whatsapp-record-design");
    await expect(
      onlineRecord.getByRole("link", { name: /^Open design/u }),
    ).toHaveAttribute("href", E2E_CANVAS_URL);
    await expect(
      onlineRecord.getByRole("link", {
        name: /red-fern\.signalstory\.co\.za/u,
      }),
    ).toHaveAttribute("href", E2E_SITE_URL);
    await proofShot(page, onlineRecord, "05-contact-record-design.png");
  });

  test("a lead outside the flow has no Design section on its record", async ({
    page,
  }) => {
    await installWhatsAppMockBridge(page, "light", { deskFixture: true });
    await installLogoPreview(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await gotoWhatsAppScreen(page, `/channels/${OUTREACH_CHANNEL_ID}`);
    await expect(page.getByTestId("outreach-desk-needs-you")).toBeVisible();
    await page.getByTestId("channel-view-tab-chats").click();
    await page.getByTestId(`whatsapp-contact-${CORNER_COTTAGE_WA_ID}`).click();
    await expect(page.getByTestId("whatsapp-record-design")).toHaveCount(0);
  });
});
