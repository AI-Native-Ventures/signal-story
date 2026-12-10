import { expect, test } from "@playwright/test";

import { installRelayBridge, TEST_IDENTITIES } from "../helpers/bridge";

const LIVE_ENABLED = process.env.BUZZ_E2E_COMPANY_TEAM_LIVE === "1";

function required(name: string, value: string | undefined): string {
  if (!value) throw new Error(`${name} is required for the live Team gate`);
  return value;
}

function websocketUrl(httpUrl: string): string {
  return httpUrl.replace(/^http/, "ws");
}

async function relaySelfPubkey(relayHttpUrl: string): Promise<string> {
  const response = await fetch(new URL("/", relayHttpUrl), {
    headers: { Accept: "application/nostr+json" },
  });
  if (!response.ok) throw new Error("The live relay NIP-11 request failed.");
  const relayInfo: unknown = await response.json();
  if (
    relayInfo === null ||
    typeof relayInfo !== "object" ||
    typeof (relayInfo as { self?: unknown }).self !== "string"
  ) {
    throw new Error("The live relay does not advertise its signing identity.");
  }
  return (relayInfo as { self: string }).self;
}

test.describe("company Team live relay journey", () => {
  test.skip(
    !LIVE_ENABLED,
    "set BUZZ_E2E_COMPANY_TEAM_LIVE=1 for the isolated live relay gate",
  );

  test("keeps the human profile position across reload", async ({ page }) => {
    test.setTimeout(120_000);
    const relayA = required(
      "BUZZ_E2E_COMPANY_TEAM_RELAY_A",
      process.env.BUZZ_E2E_COMPANY_TEAM_RELAY_A,
    );
    const relaySelf = await relaySelfPubkey(relayA);
    await page.addInitScript(
      ({ relayA, pubkey }) => {
        window.localStorage.setItem(
          "buzz-communities",
          JSON.stringify([
            {
              id: "company-team-live-a",
              name: "Team Relay A",
              relayUrl: relayA,
              pubkey,
              addedAt: "2026-01-01T00:00:00.000Z",
            },
          ]),
        );
        window.localStorage.setItem(
          "buzz-active-community-id",
          "company-team-live-a",
        );
      },
      {
        relayA: websocketUrl(relayA),
        pubkey: TEST_IDENTITIES.tyler.pubkey,
      },
    );
    await installRelayBridge(page, "tyler", {
      relayHttpUrl: relayA,
      relaySelf,
      relayRequiresMembership: true,
      skipCommunitySeed: true,
    });

    await page.goto("/#/team");
    await expect(page.getByTestId("company-team-screen")).toBeVisible({
      timeout: 20_000,
    });
    const ownerRow = page.getByTestId(
      `company-team-member-${TEST_IDENTITIES.tyler.pubkey}`,
    );
    await expect(ownerRow).toBeVisible();
    await ownerRow.click();
    const profile = page.getByTestId("company-team-member-profile");
    const role = page.getByTestId("company-human-role");
    await expect(profile).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Edit role and reporting" }),
    ).toHaveCount(0);
    await expect(role).toBeVisible();
    const positionBeforeReload = await role.innerText();

    await page.reload();
    await expect(profile).toBeVisible({ timeout: 20_000 });
    await expect(role).toHaveText(positionBeforeReload);

    await page.goto("/#/team");
    await expect(page.getByTestId("company-team-screen")).toBeVisible();
    await expect(page.getByTestId("company-team-list")).toBeVisible();
    await ownerRow.waitFor({ state: "visible" });
    await ownerRow.click();
    await expect(profile).toBeVisible();
    await expect(role).toHaveText(positionBeforeReload);
  });
});
