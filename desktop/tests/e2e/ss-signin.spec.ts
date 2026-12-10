// Sign in by email link, in the real app against a real local relay (SS_TEST_ENDPOINTS=1).
//
//   SS_E2E_RELAY_BIN=<buzz-relay> SS_E2E_DATABASE_URL=<db with the schema applied> \
//   pnpm -C desktop build:ss-e2e-host   (once: the native host without the OS key store, in its own target directory)
//   pnpm -C desktop test:ss-app
//
// A person types the work email, asks for a link, opens it (the OS hands the app `signalstory://auth?t=...`), and the
// app swaps the link for a session and shows "Set up this computer" (this device has no computer row yet). The mail is
// read from the relay's test mailbox, never from a real inbox. The address is a test one (example.test).
import { expect, test } from "@playwright/test";
import { launchApp } from "../helpers/ssApp";
import { type LocalRelay, startLocalRelay } from "../helpers/ssRelay";

const ADMIN_EMAIL = "ada@example.test";
// The second check asks for its own link: the relay allows one link per address every 30 seconds, so it must not
// share an address with the first check.
const SECOND_ADMIN_EMAIL = "grace@example.test";

let relay: LocalRelay;

test.beforeAll(async () => {
  relay = await startLocalRelay({ adminEmail: ADMIN_EMAIL, adminName: "Ada" });
  relay.addAdmin(SECOND_ADMIN_EMAIL, "Grace");
});

test.afterAll(async () => {
  await relay?.stop();
});

function deepLinkFrom(mailLink: string): string {
  const token = new URL(mailLink).searchParams.get("t");
  expect(token, "the mail link carries a token").toMatch(/^[A-Za-z0-9_-]{43}$/);
  return `signalstory://auth?t=${token}`;
}

test("a signed-out app lands on Sign in, and the emailed link signs this computer in", async () => {
  const app = await launchApp({ apiBase: relay.url, width: 1440, height: 900 });
  try {
    const { page } = app;
    await expect(page.getByRole("heading", { name: "Sign in" })).toBeVisible({
      timeout: 60_000,
    });
    expect(page.url()).toContain("#/signin");

    await page.getByLabel("Email").fill(ADMIN_EMAIL);
    await page
      .getByRole("button", { name: "Email me a link to sign in" })
      .click();
    await expect(
      page.getByRole("heading", { name: "Check your email" }),
    ).toBeVisible();
    await expect(page.getByText(ADMIN_EMAIL)).toBeVisible();

    await expect
      .poll(
        async () =>
          (await fetch(`${relay.url}/api/ss/test/last-mail?to=${ADMIN_EMAIL}`))
            .status,
        {
          timeout: 15_000,
        },
      )
      .toBe(200);
    const mail = await relay.lastMail(ADMIN_EMAIL);
    expect(mail.link, "the sign-in mail has a link").toBeTruthy();

    await app.openDeepLink(deepLinkFrom(mail.link as string));

    await expect(
      page.getByRole("heading", { name: "Set up this computer" }),
    ).toBeVisible({ timeout: 30_000 });
    expect(page.url()).toContain("#/first-run");
  } finally {
    await app.close();
  }
});

test("a link that was already used shows the expired card, and a new link can be asked for", async () => {
  const first = await launchApp({
    apiBase: relay.url,
    width: 1440,
    height: 900,
  });
  let used: string;
  try {
    await expect(
      first.page.getByRole("heading", { name: "Sign in" }),
    ).toBeVisible({
      timeout: 60_000,
    });
    await first.page.getByLabel("Email").fill(SECOND_ADMIN_EMAIL);
    await first.page
      .getByRole("button", { name: "Email me a link to sign in" })
      .click();
    await expect(
      first.page.getByRole("heading", { name: "Check your email" }),
    ).toBeVisible();
    await expect
      .poll(
        async () =>
          (
            await fetch(
              `${relay.url}/api/ss/test/last-mail?to=${SECOND_ADMIN_EMAIL}`,
            )
          ).status,
      )
      .toBe(200);
    used = deepLinkFrom(
      (await relay.lastMail(SECOND_ADMIN_EMAIL)).link as string,
    );
    await first.openDeepLink(used);
    await expect(
      first.page.getByRole("heading", { name: "Set up this computer" }),
    ).toBeVisible({ timeout: 30_000 });
  } finally {
    await first.close();
  }

  // A second computer (a fresh profile) opens the same, already spent link.
  const second = await launchApp({
    apiBase: relay.url,
    width: 1440,
    height: 900,
  });
  try {
    await expect(
      second.page.getByRole("heading", { name: "Sign in" }),
    ).toBeVisible({
      timeout: 60_000,
    });
    await second.openDeepLink(used);
    await expect(
      second.page.getByRole("heading", { name: "This link has expired" }),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      second.page.getByRole("link", { name: "Send a new link" }),
    ).toBeVisible();
  } finally {
    await second.close();
  }
});
