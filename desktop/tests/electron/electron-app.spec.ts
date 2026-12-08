import { randomUUID } from "node:crypto";
import path from "node:path";

import { expect, test } from "@playwright/test";

import {
  DEFAULT_RELAY_URL,
  PROXY_RELAY_URL,
  closeElectron,
  createUserDataDir,
  fixtureIdentity,
  finishElectronTest,
  launchElectron,
  readDiagnosticTail,
  publishChannelMessage,
  startTcpRelayProxy,
  waitForRelayMessage,
  type RunningElectron,
  type TcpRelayProxy,
  type TestIdentity,
} from "./helpers";

async function assertLanding(page: RunningElectron["page"]) {
  await expect(page.getByTestId("machine-onboarding-gate")).toBeVisible({
    timeout: 60_000,
  });
  await expect(page.getByTestId("native-startup-error")).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Create a new identity key" }),
  ).toBeVisible();
}

async function onboardToCommunity(
  running: RunningElectron,
  identity: TestIdentity,
  communityUrl: string,
  _displayName: string,
): Promise<string> {
  const { page } = running;
  await assertLanding(page);
  await page.getByRole("button", { name: "Use an existing key" }).click();
  await page.getByTestId("nostr-import-nsec-input").fill(identity.nsec);
  await page.getByTestId("nostr-import-submit").click();

  await expect(page.getByTestId("onboarding-page-2")).toBeVisible({
    timeout: 30_000,
  });
  await page.getByTestId("onboarding-setup-skip").click();
  await expect(page.getByTestId("welcome-setup")).toBeVisible();
  await page.getByTestId("community-choice-existing").click();
  await page.getByTestId("existing-choice-member").click();
  await page.getByTestId("invite-redeem-input").fill(communityUrl);
  await expect(page.getByTestId("invite-redeem-submit")).toBeEnabled();
  await page.getByTestId("invite-redeem-submit").click();

  await expect(page.getByTestId("channel-general")).toBeVisible({
    timeout: 60_000,
  });
  await page.getByTestId("channel-general").click();
  await expect(page.getByTestId("chat-title")).toHaveText("general", {
    timeout: 20_000,
  });
  await expect(page.getByTestId("message-input")).toBeVisible();
  const channelId = await page
    .getByTestId("channel-general")
    .getAttribute("data-channel-id");
  if (!channelId) throw new Error("The visible #general channel has no id.");
  return channelId;
}

async function enterMessage(
  running: RunningElectron,
  content: string,
  timeoutMs = 15_000,
) {
  await running.page.getByTestId("message-input").fill(content);
  await expect(running.page.getByTestId("send-message")).toBeEnabled();
  await running.page.getByTestId("send-message").click();
  await expect(running.page.getByTestId("message-timeline")).toContainText(
    content,
    { timeout: timeoutMs },
  );
}

function messageText(prefix: string) {
  return `${prefix} ${Date.now()} ${randomUUID()}`;
}

function hasChannelTag(tags: string[][], channelId: string) {
  return tags.some((tag) => tag[0] === "h" && tag[1] === channelId);
}

test("an update quit closes the window and ends the app instead of leaving it running hidden", async ({
  browserName: _browserName,
}, testInfo) => {
  // GUARD: quit-coordinator.mjs as wired in main.mjs, in the real app. Once an update is
  // staged, Electron's updater says so (`before-quit-for-update`), closes every window and
  // quits only when all of them are closed. The main window used to refuse the close on macOS
  // and hide instead, so the app stayed alive with no window and the installer waited for
  // ever. This does exactly what the updater does and expects the app to end.
  const userDataDir = createUserDataDir(testInfo);
  const applications: RunningElectron[] = [];
  try {
    const running = await launchElectron(userDataDir);
    applications.push(running);
    const ended = new Promise<"ended">((resolve) =>
      running.application.once("close", () => resolve("ended")),
    );
    await running.application.evaluate(({ autoUpdater, BrowserWindow }) => {
      autoUpdater.emit("before-quit-for-update");
      for (const window of BrowserWindow.getAllWindows()) window.close();
    });
    // No real installer asks the app to terminate here, so the app quits by itself after its
    // ten second wait for one.
    const outcome = await Promise.race([
      ended,
      new Promise<"still running">((resolve) =>
        setTimeout(() => resolve("still running"), 45_000),
      ),
    ]);
    expect(outcome).toBe("ended");
    running.closed = true;
  } finally {
    await finishElectronTest(testInfo, userDataDir, applications);
  }
});

test("real Electron reaches the onboarding landing without a native startup error", async ({
  browserName: _browserName,
}, testInfo) => {
  const userDataDir = createUserDataDir(testInfo);
  const applications: RunningElectron[] = [];
  try {
    const running = await launchElectron(userDataDir);
    applications.push(running);
    await assertLanding(running.page);
  } finally {
    await finishElectronTest(testInfo, userDataDir, applications);
  }
});

test("imports a generated key, reconnects to the seeded community, and shows general", async ({
  browserName: _browserName,
}, testInfo) => {
  const userDataDir = createUserDataDir(testInfo);
  const applications: RunningElectron[] = [];
  try {
    const identity = fixtureIdentity("onboarding-member");
    const running = await launchElectron(userDataDir);
    applications.push(running);
    await onboardToCommunity(
      running,
      identity,
      DEFAULT_RELAY_URL,
      "Electron E2E Member",
    );
    await expect(running.page.getByTestId("channel-general")).toBeVisible();
  } finally {
    await finishElectronTest(testInfo, userDataDir, applications);
  }
});

test("a typed channel message appears in Electron and is readable by an independent Nostr client", async ({
  browserName: _browserName,
}, testInfo) => {
  test.setTimeout(120_000);
  const userDataDir = createUserDataDir(testInfo);
  const applications: RunningElectron[] = [];
  let proxy: TcpRelayProxy | undefined;
  try {
    const identity = fixtureIdentity("send-member");
    proxy = await startTcpRelayProxy({
      timelinePath: path.join(userDataDir, "send-relay-proxy.timeline.log"),
    });
    const running = await launchElectron(userDataDir, PROXY_RELAY_URL);
    applications.push(running);
    const generalChannelId = await onboardToCommunity(
      running,
      identity,
      DEFAULT_RELAY_URL,
      "Electron Sender",
    );

    const content = messageText("Electron relay send");
    await enterMessage(running, content, 40_000);

    const saved = await waitForRelayMessage(
      DEFAULT_RELAY_URL,
      identity.publicKey,
      content,
      40_000,
      generalChannelId,
    );
    expect(saved).toBeDefined();
    expect(saved?.kind).toBe(9);
    expect(saved?.pubkey).toBe(identity.publicKey);
    expect(hasChannelTag(saved?.tags ?? [], generalChannelId)).toBe(true);
  } finally {
    await finishElectronTest(testInfo, userDataDir, applications, proxy);
  }
});

test("an independent Nostr client message reaches the open Electron channel within ten seconds", async ({
  browserName: _browserName,
}, testInfo) => {
  const userDataDir = createUserDataDir(testInfo);
  const applications: RunningElectron[] = [];
  try {
    const identity = fixtureIdentity("receive-member");
    const running = await launchElectron(userDataDir);
    applications.push(running);
    const generalChannelId = await onboardToCommunity(
      running,
      identity,
      DEFAULT_RELAY_URL,
      "Electron Receiver",
    );

    const externalIdentity = fixtureIdentity("receive-publisher");
    const content = messageText("Independent Nostr client");
    const startedAt = Date.now();
    const event = await publishChannelMessage(
      DEFAULT_RELAY_URL,
      externalIdentity,
      content,
      generalChannelId,
    );
    await running.page
      .getByTestId("message-timeline")
      .getByText(content, { exact: true })
      .waitFor({ timeout: 10_000 });
    const receivedInMs = Date.now() - startedAt;
    console.log(
      `External event ${event.id} reached Electron in ${receivedInMs}ms`,
    );
    expect(receivedInMs).toBeLessThanOrEqual(10_000);
  } finally {
    await finishElectronTest(testInfo, userDataDir, applications);
  }
});

test("relaunching the same Electron user data restores general history without onboarding", async ({
  browserName: _browserName,
}, testInfo) => {
  const userDataDir = createUserDataDir(testInfo);
  const applications: RunningElectron[] = [];
  try {
    const identity = fixtureIdentity("restart-member");
    let running = await launchElectron(userDataDir);
    applications.push(running);
    const generalChannelId = await onboardToCommunity(
      running,
      identity,
      DEFAULT_RELAY_URL,
      "Electron Restart Member",
    );

    const externalIdentity = fixtureIdentity("restart-publisher");
    const previousMessages = [
      messageText("External before Electron restart"),
      messageText("Another external message before Electron restart"),
    ];
    for (const content of previousMessages) {
      await publishChannelMessage(
        DEFAULT_RELAY_URL,
        externalIdentity,
        content,
        generalChannelId,
      );
      await expect(running.page.getByTestId("message-timeline")).toContainText(
        content,
        { timeout: 10_000 },
      );
    }

    await closeElectron(running);
    running = await launchElectron(userDataDir);
    applications.push(running);
    await expect(running.page.getByTestId("native-startup-error")).toHaveCount(
      0,
    );
    await expect(
      running.page.getByTestId("machine-onboarding-gate"),
    ).toHaveCount(0);
    await expect(running.page.getByTestId("welcome-setup")).toHaveCount(0);
    await expect(running.page.getByTestId("channel-general")).toBeVisible({
      timeout: 60_000,
    });
    await running.page.getByTestId("channel-general").click();
    await expect(running.page.getByTestId("chat-title")).toHaveText("general");
    for (const content of previousMessages) {
      await expect(running.page.getByTestId("message-timeline")).toContainText(
        content,
        { timeout: 20_000 },
      );
    }
  } finally {
    await finishElectronTest(testInfo, userDataDir, applications);
  }
});

test("real TCP relay outage reconnects Electron for inbound and outbound messages", async ({
  browserName: _browserName,
}, testInfo) => {
  test.setTimeout(150_000);
  const userDataDir = createUserDataDir(testInfo);
  const applications: RunningElectron[] = [];
  let proxy: TcpRelayProxy | undefined;
  try {
    const identity = fixtureIdentity("reconnect-member");
    let generalChannelId = "";
    proxy = await startTcpRelayProxy({
      timelinePath:
        process.env.COLONY_ELECTRON_PROXY_LOG ??
        path.join(userDataDir, "relay-proxy.timeline.log"),
    });
    const running = await launchElectron(userDataDir);
    applications.push(running);
    generalChannelId = await onboardToCommunity(
      running,
      identity,
      PROXY_RELAY_URL,
      "Electron Reconnect Member",
    );
    await expect
      .poll(() => proxy?.snapshot().activeConnections ?? 0, { timeout: 15_000 })
      .toBeGreaterThan(0);
    const beforeDrop = proxy.snapshot();
    const electronWindowCount = running.application.windows().length;
    console.log(`TCP proxy before outage: ${JSON.stringify(beforeDrop)}`);

    const outage = await proxy.dropAndBlock(3_000);
    expect(outage.droppedConnections).toBeGreaterThan(0);
    expect(proxy.snapshot().acceptingConnections).toBe(true);

    const inboundContent = messageText(
      "After real TCP outage from external client",
    );
    const externalIdentity = fixtureIdentity("reconnect-publisher");
    const inboundEvent = await publishChannelMessage(
      PROXY_RELAY_URL,
      externalIdentity,
      inboundContent,
      generalChannelId,
    );
    let inboundError: string | null = null;
    try {
      await running.page
        .getByTestId("message-timeline")
        .getByText(inboundContent, { exact: true })
        .waitFor({ timeout: 10_000 });
    } catch (error) {
      inboundError = error instanceof Error ? error.message : String(error);
    }

    const outboundContent = messageText("After real TCP outage from Electron");
    let outboundError: string | null = null;
    try {
      await running.page.getByTestId("message-input").fill(outboundContent, {
        timeout: 15_000,
      });
      await running.page.getByTestId("send-message").click({ timeout: 15_000 });
      await running.page
        .getByTestId("message-timeline")
        .getByText(outboundContent, { exact: true })
        .waitFor({ timeout: 15_000 });
    } catch (error) {
      outboundError = error instanceof Error ? error.message : String(error);
    }

    let outboundEvent: Awaited<ReturnType<typeof waitForRelayMessage>>;
    let relayReadError: string | null = null;
    try {
      outboundEvent = await waitForRelayMessage(
        PROXY_RELAY_URL,
        identity.publicKey,
        outboundContent,
        15_000,
        generalChannelId,
      );
    } catch (error) {
      relayReadError = error instanceof Error ? error.message : String(error);
    }
    const proxyAfterRecovery = proxy.snapshot();
    const reconnectFailures = [
      inboundError ? `inbound not rendered: ${inboundError}` : null,
      outboundError ? `outbound UI action failed: ${outboundError}` : null,
      !outboundEvent
        ? `outbound event missing from relay; read error=${relayReadError ?? "none"}`
        : null,
      outboundEvent && !hasChannelTag(outboundEvent.tags, generalChannelId)
        ? "outbound event did not retain the general h tag"
        : null,
    ].filter((failure): failure is string => failure !== null);

    if (reconnectFailures.length > 0) {
      const observation = {
        failures: reconnectFailures,
        inboundEventId: inboundEvent.id,
        proxyBeforeDrop: beforeDrop,
        proxyAfterRecovery,
        electronWindowCount,
        electronLogs: running.logs.slice(-180),
        nativeHostStderr: readDiagnosticTail(running.nativeHostLogPath)
          .toString("utf8")
          .slice(-12_000),
        relayLogTail: process.env.COLONY_ELECTRON_RELAY_LOG
          ? readDiagnosticTail(process.env.COLONY_ELECTRON_RELAY_LOG)
              .toString("utf8")
              .slice(-12_000)
          : "not configured",
        proxyLogs: proxy.logs.slice(-40),
      };
      console.error(
        `[electron-reconnect-observation] ${JSON.stringify(observation, null, 2)}`,
      );
    }

    expect(inboundError).toBeNull();
    expect(outboundError).toBeNull();
    expect(outboundEvent?.kind).toBe(9);
    expect(outboundEvent?.pubkey).toBe(identity.publicKey);
    expect(hasChannelTag(outboundEvent?.tags ?? [], generalChannelId)).toBe(
      true,
    );
    expect(proxyAfterRecovery.acceptingConnections).toBe(true);
    console.log(
      `TCP proxy after outage: ${JSON.stringify(proxyAfterRecovery)}`,
    );
    console.log(
      `Reconnect events accepted inbound=${inboundEvent.id} outbound=${outboundEvent?.id ?? "missing"}`,
    );
  } finally {
    await finishElectronTest(testInfo, userDataDir, applications, proxy);
  }
});
