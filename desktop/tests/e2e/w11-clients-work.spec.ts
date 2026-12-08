import { expect, test } from "@playwright/test";

import { installMockBridge } from "../helpers/bridge";

const OLIVE_CLIENT_ID = "1e1a7000-0000-4000-8000-000000000011";
const _NORTHLINE_CLIENT_ID = "1e1a7000-0000-4000-8000-000000000013";
const MISSING_CLIENT_ID = "1e1a7000-0000-4000-8000-000000000099";
const _OLIVE_WORK_ID = "b1b17000-0000-4000-8000-000000000001";

async function openReferenceWorkspace(
  page: import("@playwright/test").Page,
  route: string,
  role: "owner" | "admin" | "member" = "owner",
  recordStatuses?: { clientStatus?: string; workStatus?: string },
  rejectBusinessRecordEvents?: Array<{ kind: number; reason: string }>,
) {
  await installMockBridge(page, {
    referenceWorkspace: true,
    referenceWorkspaceRole: role,
    referenceWorkspaceClientStatus: recordStatuses?.clientStatus,
    referenceWorkspaceWorkStatus: recordStatuses?.workStatus,
    // Seeded with the workspace. Setting window.__BUZZ_E2E_REJECT_... after
    // navigation races the bridge's own seeding, which resets the list.
    ...(rejectBusinessRecordEvents
      ? {
          referenceWorkspaceRejectBusinessRecordEvents:
            rejectBusinessRecordEvents,
        }
      : {}),
  });
  await page.goto(route);
}

test("client directory opens its exact client record and work channel", async ({
  page,
}) => {
  await openReferenceWorkspace(page, "/#/clients");

  const rows = page.getByRole("table", { name: "Clients" }).getByRole("row");
  // The header row and one row per client.
  await expect(rows).toHaveCount(4);
  await expect(page.getByRole("table")).toContainText("The Olive House");
  await expect(page.getByRole("table")).toContainText("Cedar Café");
  await expect(page.getByRole("table")).toContainText("Northline Interiors");
  await expect(page.getByRole("table")).toContainText("Onboarding");

  await page.getByRole("link", { name: "The Olive House" }).click();
  await expect(page).toHaveURL(new RegExp(`/clients/${OLIVE_CLIENT_ID}$`));
  await expect(
    page.getByRole("heading", { name: "The Olive House" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Client channel" }).first(),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Client channel" }),
  ).toHaveCount(1);
  await expect(page.getByText("Active", { exact: true }).first()).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Archive client" }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Restore client" }),
  ).toHaveCount(0);
  await expect(
    page.getByText("Produce the spring content campaign"),
  ).toBeVisible();
});

test("an unavailable client route does not fall back to another client", async ({
  page,
}) => {
  await openReferenceWorkspace(page, `/#/clients/${MISSING_CLIENT_ID}`);

  await expect(
    page.getByText(
      "This client is unavailable to the current identity in this business.",
    ),
  ).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "The Olive House" }),
  ).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Cedar Café" })).toHaveCount(
    0,
  );
});
