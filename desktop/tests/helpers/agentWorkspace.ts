import { expect, type Page } from "@playwright/test";
import { generateSecretKey, getPublicKey } from "nostr-tools/pure";

import { installMockBridge, TEST_IDENTITIES } from "./bridge";

type MockOptions = NonNullable<Parameters<typeof installMockBridge>[1]>;

/**
 * Opens an agent's profile panel and waits for its agent controls (Start or
 * Stop). They only render while the managed agent record exists, so tests use
 * this to prove a record survived.
 */
export async function openManagedAgentProfile(
  page: Page,
  pubkey: string,
): Promise<void> {
  await openAgentProfilePanel(page, pubkey);
  await expect(
    page.getByTestId("user-profile-agent-primary-action"),
  ).toBeVisible({ timeout: 10_000 });
}

/**
 * Opens a person's or agent's profile side panel by deep link. The panel is
 * hosted by the home route (`/?profile=`): the home feed in the classic layout
 * and the profile host in the map shell.
 */
export async function openAgentProfilePanel(
  page: Page,
  pubkey: string,
): Promise<void> {
  await page.evaluate((target) => {
    window.location.hash = `/?profile=${target}`;
  }, pubkey);
  await expect(profilePanel(page)).toBeVisible({ timeout: 10_000 });
}

/** The open profile panel, wherever the layout hosts it. */
export function profilePanel(page: Page) {
  return page
    .locator(
      '[data-testid="user-profile-panel"], [data-testid="home-user-profile-panel"]',
    )
    .first();
}

/**
 * Opens the create-agent dialog the way a person reaches it now that the
 * agents directory is gone: the top-bar search action "Create a new agent".
 */
export async function openCreateAgentDialog(page: Page): Promise<void> {
  await page.getByTestId("open-search").click();
  await page.getByTestId("search-result-action-create-agent").click();
  await expect(page.getByTestId("persona-dialog")).toBeVisible({
    timeout: 10_000,
  });
}

/**
 * Mock bridge for the Team screen and the agent page. Both read the company
 * membership snapshot, so the signed-in person is its owner and every managed
 * agent also appears as a relay agent owned by them. Pass any other mock
 * option as usual; an explicit `relayMembers` or `relayAgents` wins.
 */
export async function installTeamBridge(
  page: Page,
  mock: MockOptions = {},
): Promise<void> {
  const owner = TEST_IDENTITIES.tyler;
  await page.addInitScript(
    (identity) =>
      localStorage.setItem(
        "buzz:e2e-identity-override.v1",
        JSON.stringify(identity),
      ),
    owner,
  );
  await installMockBridge(page, {
    relaySelf: getPublicKey(generateSecretKey()),
    relayMembers: [{ pubkey: owner.pubkey, role: "owner" }],
    relayAgents: (mock.managedAgents ?? []).map((agent) => ({
      pubkey: agent.pubkey,
      name: agent.name ?? "Agent",
      ownerPubkey: owner.pubkey,
      status: "unknown" as const,
    })),
    ...mock,
  });
}
