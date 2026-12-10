import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { browserSessionCredential } from "./session-identity.mjs";
import { createBrokerClient } from "./broker-client.mjs";
import { createBrowserAgentHost } from "./browser-agent-host.mjs";
import { createFakePageDriver, until } from "./fake-page-driver.test.mjs";

const AGENT = "a".repeat(64);
const SCOUT_TWO = "b".repeat(64);
const TASK = "conversation:11111111-1111-4111-8111-111111111111";
const COMMUNITY = "https://relay.example";

function tmpSocket() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bah-"));
  return { dir, socketPath: path.join(dir, "s", "b.sock") };
}

test("disabled host creates nothing and refuses every request", async () => {
  const host = await createBrowserAgentHost({ enabled: false });
  assert.equal(host.enabled, false);
  assert.deepEqual(host.env, {});
  await assert.rejects(host.handleRequest("agent-grant", {}), /not enabled/u);
  await host.stop();
  const off = await createBrowserAgentHost();
  assert.deepEqual(off.env, {});
});

test("an enabled host requires a driver", async () => {
  await assert.rejects(createBrowserAgentHost({ enabled: true }), /driver/u);
});

test("enabled host exports exactly the Signal Story ACP environment contract", async () => {
  const { dir, socketPath } = tmpSocket();
  const driver = createFakePageDriver();
  const host = await createBrowserAgentHost({
    enabled: true,
    driver,
    execPath: "/Applications/Signal Story.app/Contents/MacOS/Signal Story",
    scriptPath: "/x/mcp-server.mjs",
    socketPath,
    secret: "k".repeat(32),
  });
  assert.deepEqual(Object.keys(host.env).sort(), [
    "COLONY_BROWSER_BROKER_MASTER",
    "COLONY_BROWSER_BROKER_SOCKET",
    "COLONY_BROWSER_MCP_COMMAND",
    "COLONY_BROWSER_MCP_RUN_AS_NODE",
    "COLONY_BROWSER_MCP_SCRIPT",
  ]);
  assert.equal(host.env.COLONY_BROWSER_MCP_RUN_AS_NODE, "1");
  assert.equal(host.env.COLONY_BROWSER_BROKER_SOCKET, socketPath);
  await host.stop();
  fs.rmSync(dir, { recursive: true, force: true });
});

test("the person facing API creates, widens, confirms and revokes grants", async () => {
  const { dir, socketPath } = tmpSocket();
  const driver = createFakePageDriver();
  driver.addTab({
    id: "tab-1",
    url: "https://shop.example/cart",
    title: "Cart",
    controlOwner: "human",
    page: {
      text: "x",
      elements: [{ backend: 12, role: "button", name: "Pay now", extra: {} }],
    },
  });
  const secret = "k".repeat(32);
  const host = await createBrowserAgentHost({
    enabled: true,
    driver,
    execPath: "/bin/node",
    scriptPath: "/x/mcp.mjs",
    socketPath,
    secret,
    chooseFile: async () => ({
      path: "/Users/me/a.pdf",
      name: "a.pdf",
      size: 5,
    }),
  });
  const events = [];
  host.onEvent((event) => events.push(event));
  const client = createBrokerClient({
    socketPath,
    secret: browserSessionCredential(secret, {
      agentId: AGENT,
      taskId: TASK,
      communityOrigin: COMMUNITY,
    }),
    agent: AGENT,
    taskId: TASK,
    communityOrigin: COMMUNITY,
  });
  client.start();
  await until(() => client.isReady());
  assert.deepEqual(await client.listTools(), []);

  const grant = await host.handleRequest("agent-grant", {
    agentId: AGENT,
    taskId: TASK,
    communityOrigin: COMMUNITY,
    businessId: "biz-1",
    tabId: "tab-1",
    allowedOrigins: ["https://shop.example"],
  });
  assert.ok(!JSON.stringify(grant).toLowerCase().includes("token"));
  assert.equal(driver.tabs.get("tab-1").controlOwner, "agent");
  await until(async () => (await client.listTools()).length > 0);

  const result = await client.callTool("browser_snapshot", { tab: "tab-1" });
  assert.equal(result.ok, true);
  const ref = /\[ref=(e\d+)\]/u.exec(result.snapshot)[1];

  const pendingClick = client.callTool("browser_click", { tab: "tab-1", ref });
  const request = await until(() =>
    events.find((event) => event.type === "confirmation-requested"),
  );
  assert.equal((await host.handleRequest("agent-pending", {})).length, 1);
  assert.deepEqual(
    await host.handleRequest("agent-confirm", { actionId: request.actionId }),
    { resolved: true },
  );
  assert.equal((await pendingClick).ok, true);

  const widened = await host.handleRequest("agent-approve-origin", {
    grantId: grant.id,
    url: "https://pay.example/checkout",
  });
  assert.ok(widened.allowedOrigins.includes("https://pay.example"));
  await assert.rejects(
    host.handleRequest("agent-approve-origin", {
      grantId: grant.id,
      url: "http://127.0.0.1:9",
    }),
  );

  const upload = await host.handleRequest("agent-choose-upload", {
    grantId: grant.id,
  });
  assert.deepEqual([upload.name, upload.size], ["a.pdf", 5]);
  assert.ok(upload.uploadId.startsWith("u-"));
  assert.ok(!JSON.stringify(upload).includes("/Users/me"));

  const log = await host.handleRequest("agent-log", { grantId: grant.id });
  assert.ok(log.length >= 2);
  assert.ok(!JSON.stringify(log).includes("/Users/me"));

  assert.deepEqual(
    await host.handleRequest("agent-revoke", { grantId: grant.id }),
    { revoked: true },
  );
  await until(async () => (await client.listTools()).length === 0);
  assert.equal(driver.tabs.get("tab-1").controlOwner, "human");
  client.close();
  await host.stop();
  fs.rmSync(dir, { recursive: true, force: true });
});

test("invalid requests are rejected before reaching the broker", async () => {
  const { dir, socketPath } = tmpSocket();
  const host = await createBrowserAgentHost({
    enabled: true,
    driver: createFakePageDriver(),
    execPath: "/bin/node",
    scriptPath: "/x/mcp.mjs",
    socketPath,
    secret: "k".repeat(32),
  });
  for (const [action, payload] of [
    ["agent-grant", {}],
    [
      "agent-grant",
      {
        agentId: "a",
        taskId: "t",
        businessId: "b",
        tabId: "x",
        allowedOrigins: ["file:///etc"],
      },
    ],
    ["agent-revoke", {}],
    ["agent-confirm", { actionId: 5 }],
    ["agent-approve-origin", { grantId: "g" }],
    ["agent-evaluate", {}],
    [5, {}],
    ["agent-grant", []],
  ]) {
    await assert.rejects(
      host.handleRequest(action, payload),
      Error,
      String(action),
    );
  }
  assert.deepEqual(
    await host
      .handleRequest("agent-choose-upload", { grantId: "g" })
      .catch(() => "rejected"),
    "rejected",
  );
  await host.stop();
  fs.rmSync(dir, { recursive: true, force: true });
});

test("stopping the host revokes every grant and closes the channel", async () => {
  const { dir, socketPath } = tmpSocket();
  const driver = createFakePageDriver();
  driver.addTab({
    id: "tab-1",
    url: "https://shop.example/",
    controlOwner: "human",
  });
  const host = await createBrowserAgentHost({
    enabled: true,
    driver,
    execPath: "/bin/node",
    scriptPath: "/x/mcp.mjs",
    socketPath,
    secret: "k".repeat(32),
  });
  const grant = await host.handleRequest("agent-grant", {
    agentId: AGENT,
    taskId: TASK,
    communityOrigin: COMMUNITY,
    businessId: "biz-1",
    tabId: "tab-1",
    allowedOrigins: ["https://shop.example"],
  });
  await host.stop();
  assert.equal(host.capabilities.getGrant(grant.id).state, "revoked");
  assert.equal(fs.existsSync(socketPath), false);
  fs.rmSync(dir, { recursive: true, force: true });
});

test("default access: a first browser call becomes an event, the app's grant answers it, the tab is used", async (t) => {
  const { dir, socketPath } = tmpSocket();
  const driver = createFakePageDriver();
  driver.addTab({
    id: "tab-1",
    url: "about:blank",
    controlOwner: "human",
    page: { text: "", elements: [] },
  });
  const secret = "k".repeat(32);
  const host = await createBrowserAgentHost({
    enabled: true,
    defaultAccess: true,
    brokerOptions: {
      resolver: async () => [{ address: "93.184.216.34", family: 4 }],
    },
    driver,
    execPath: "/bin/node",
    scriptPath: "/x/mcp.mjs",
    socketPath,
    secret,
  });
  assert.equal(host.defaultAccess, true);
  const events = [];
  host.onEvent((event) => events.push(event));
  const client = createBrokerClient({
    socketPath,
    secret: browserSessionCredential(secret, {
      agentId: AGENT,
      taskId: TASK,
      communityOrigin: COMMUNITY,
    }),
    agent: AGENT,
    taskId: TASK,
    communityOrigin: COMMUNITY,
  });
  let scoutTwo = null;
  let disposed = false;
  t.after(async () => {
    scoutTwo?.close();
    client.close();
    if (!disposed) await host.stop();
    fs.rmSync(dir, { recursive: true, force: true });
  });
  client.start();
  await until(() => client.isReady());
  assert.ok((await client.listTools()).length > 0);

  const opening = client.callTool("browser_open", {
    url: "https://news.example/a",
  });
  const asked = await until(() =>
    events.find((event) => event.type === "access-requested"),
  );
  assert.deepEqual(
    { ...asked, accessRequestId: undefined },
    {
      type: "access-requested",
      accessRequestId: undefined,
      agentId: AGENT,
      taskId: TASK,
      communityOrigin: COMMUNITY,
      resume: false,
    },
  );
  assert.match(asked.accessRequestId, /^\d+$/u);
  assert.deepEqual(await host.handleRequest("agent-access-requests", {}), [
    {
      type: "access-requested",
      accessRequestId: asked.accessRequestId,
      agentId: AGENT,
      taskId: TASK,
      communityOrigin: COMMUNITY,
      resume: false,
    },
  ]);

  // What the trusted app window does on that event.
  const grant = await host.handleRequest("agent-grant", {
    agentId: AGENT,
    taskId: TASK,
    communityOrigin: COMMUNITY,
    businessId: "biz-1",
    tabId: "tab-1",
    allowedOrigins: [],
    defaultAccess: true,
    ttlMs: 60 * 60_000,
  });
  assert.equal(grant.defaultAccess, true);
  assert.equal(driver.tabs.get("tab-1").controlOwner, "agent");

  const opened = await opening;
  assert.equal(opened.ok, true, JSON.stringify(opened));
  assert.equal(opened.tab.id, "tab-1");
  assert.equal(driver.tabs.get("tab-1").url, "https://news.example/a");

  // A second Scout has a different agent identity and therefore a different
  // session credential. It still gets the same automatic default path.
  driver.addTab({
    id: "tab-2",
    url: "about:blank",
    controlOwner: "human",
    page: { text: "", elements: [] },
  });
  // This is the person's already open, shared Facebook tab. A different
  // managed Scout must be able to discover it after its automatic grant.
  driver.addTab({
    id: "person-facebook",
    url: "https://www.facebook.com/profile.php?id=100066961456519",
    controlOwner: "human",
    title: "(20+) Facebook",
    page: { text: "", elements: [] },
  });
  scoutTwo = createBrokerClient({
    socketPath,
    secret: browserSessionCredential(secret, {
      agentId: SCOUT_TWO,
      taskId: TASK,
      communityOrigin: COMMUNITY,
    }),
    agent: SCOUT_TWO,
    taskId: TASK,
    communityOrigin: COMMUNITY,
  });
  scoutTwo.start();
  await until(() => scoutTwo.isReady());
  const secondOpening = scoutTwo.callTool("browser_tabs", {});
  const secondAsked = await until(() =>
    events.find(
      (event) =>
        event.type === "access-requested" && event.agentId === SCOUT_TWO,
    ),
  );
  assert.deepEqual(await host.handleRequest("agent-access-requests", {}), [
    {
      type: "access-requested",
      accessRequestId: secondAsked.accessRequestId,
      agentId: SCOUT_TWO,
      taskId: TASK,
      communityOrigin: COMMUNITY,
      resume: false,
    },
  ]);
  await host.handleRequest("agent-grant", {
    agentId: SCOUT_TWO,
    taskId: TASK,
    communityOrigin: COMMUNITY,
    businessId: "biz-1",
    tabId: "tab-2",
    allowedOrigins: [],
    defaultAccess: true,
    ttlMs: 60 * 60_000,
  });
  const secondTabs = await secondOpening;
  assert.equal(secondTabs.ok, true);
  const personTab = secondTabs.tabs.find((tab) => tab.id === "person-facebook");
  assert.equal(personTab?.control, "free");
  assert.equal(
    personTab?.url,
    "https://www.facebook.com/profile.php?id=100066961456519",
  );
  scoutTwo.close();

  // Stop ends it, and the next call asks again as a resume.
  await host.handleRequest("agent-revoke", { grantId: grant.id });
  const after = client.callTool("browser_tabs", {});
  const resume = await until(() =>
    events
      .filter(
        (event) => event.type === "access-requested" && event.agentId === AGENT,
      )
      .at(1),
  );
  assert.equal(resume.resume, true);
  client.close();
  await host.stop();
  disposed = true;
  assert.equal((await after).ok, false);
});

test("a host without default access refuses an empty grant and never asks the app", async () => {
  const { dir, socketPath } = tmpSocket();
  const driver = createFakePageDriver();
  driver.addTab({ id: "tab-1", url: "about:blank", controlOwner: "human" });
  const host = await createBrowserAgentHost({
    enabled: true,
    driver,
    execPath: "/bin/node",
    scriptPath: "/x/mcp.mjs",
    socketPath,
    secret: "k".repeat(32),
  });
  assert.equal(host.defaultAccess, false);
  await assert.rejects(
    host.handleRequest("agent-grant", {
      agentId: AGENT,
      taskId: TASK,
      communityOrigin: COMMUNITY,
      businessId: "biz-1",
      tabId: "tab-1",
      allowedOrigins: [],
      defaultAccess: true,
    }),
  );
  await host.stop();
  fs.rmSync(dir, { recursive: true, force: true });
});
