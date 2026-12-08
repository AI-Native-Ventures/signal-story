import { expect, test } from "@playwright/test";
import { waitForAnimations } from "../helpers/animations";
import { installMockBridge } from "../helpers/bridge";
import { appReady } from "../helpers/shell";

// Cold-boot splash hold: on a real boot the community resolves in well under
// 100ms , before the hidden Tauri window ever puts a frame on screen , so the
// loading gate keeps the working Scout up as an overlay above the already
// mounted app for a minimum visible duration, then fades out. E2E runs skip
// the hold by default (it would slow every spec's boot and block pointer
// actionability); this spec opts back in via __BUZZ_E2E__.bootSplashHoldMs.

test("boot splash overlay holds with a working Scout, then dismisses", async ({
  page,
}) => {
  await installMockBridge(page);
  // Registered after installMockBridge so it runs after the bridge's init
  // script and can extend the config it assigns.
  await page.addInitScript(() => {
    const testWindow = window as Window & {
      __BUZZ_E2E__?: { bootSplashHoldMs?: number };
    };
    testWindow.__BUZZ_E2E__ = {
      ...(testWindow.__BUZZ_E2E__ ?? {}),
      bootSplashHoldMs: 1_500,
    };
  });
  await page.goto("/");

  const overlay = page.getByTestId("boot-splash-overlay");
  await expect(overlay).toBeVisible();

  await expect(
    overlay.locator('.scout-ant[data-pose="working"] svg'),
  ).toBeVisible();
  await expect(
    overlay.locator('.bee-wing-left,img[src*="buzz-wordmark"]'),
  ).toHaveCount(0);
  await waitForAnimations(page);
  await page.screenshot({
    path: "test-results/onboarding-design/runtime-boot-scout.png",
  });

  // The app mounts and loads beneath the overlay , boot is not delayed.
  await appReady(page, { inboxHome: true });

  // After the hold elapses the overlay fades out and unmounts.
  await expect(overlay).toHaveCount(0, { timeout: 6_000 });
  await appReady(page, { inboxHome: true });
});

test("boot splash overlay is skipped when the hold is zero (e2e default)", async ({
  page,
}) => {
  await installMockBridge(page);
  await page.goto("/");

  await appReady(page, { inboxHome: true });
  await expect(page.getByTestId("boot-splash-overlay")).toHaveCount(0);
});
