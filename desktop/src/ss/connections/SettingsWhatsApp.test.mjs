// P1-T17 fix round 2 (R153): Settings shows the Signal Story WhatsApp screens, Colony's panel is mounted nowhere, and the
// webhook address is built from the app's configured relay origin. Colony and the relay are plain fakes: no network.
import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const srcRoot = path.resolve(here, "../..");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let Query;
let settings;
let services;
let app;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  Query = await import("@tanstack/react-query");
  settings = await import("../../features/settings/ui/SettingsPanels.tsx");
  services = await import("./ConnectionsServices.tsx");
  app = await import("./AppConnectionsServices.tsx");
});

const clients = [];
afterEach(() => {
  rtl.cleanup();
  for (const client of clients.splice(0)) client.clear();
});
after(() => dom.window.close());

const h = (...args) => React.createElement(...args);

const PANEL_PROPS = {
  isUpdatingDesktopNotifications: false,
  notificationErrorMessage: null,
  notificationPermission: "default",
  notificationSettings: {},
  onSetDesktopNotificationsEnabled: async () => true,
  onSetHomeBadgeEnabled: () => {},
  onSetSlotAlertsEnabled: () => {},
  onSetNotifyWhileViewing: () => {},
  onSetAllSlotAlertsEnabled: () => {},
  onSetSoundForSlot: () => {},
};

const row = (status) => ({
  kind: "whatsapp_business",
  status,
  lastErrorCode: null,
  detail: null,
});

const overview = {
  numbers: [
    {
      id: "c1",
      verifiedName: "Signal Story",
      quality: "GREEN",
      dailyNewChatCap: 30,
      sentToday: 4,
    },
  ],
  lastMessageMinutesAgo: 2,
  newChatsPerDay: "250",
};

/** Settings' WhatsApp section, exactly as the Settings screen asks for it, with fake relay calls above it. */
function mountSettings(api) {
  const client = new Query.QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  return rtl.render(
    h(
      Query.QueryClientProvider,
      { client },
      h(
        services.ConnectionsServicesProvider,
        { value: { api, openExternal: () => {} } },
        settings.renderSettingsSection("whatsapp", PANEL_PROPS),
      ),
    ),
  );
}

test("Settings, WhatsApp shows the Signal Story page and never Colony's panel", async () => {
  const view = mountSettings({
    list: async () => ({ rows: [row("healthy")] }),
    whatsappOverview: async () => overview,
  });
  await rtl.screen.findByText("Number 1");
  const text = view.container.textContent;
  for (const word of ["WhatsApp Business", "Connected", "Signal Story"]) {
    assert.ok(text.includes(word), word);
  }
  // Colony's panel carries these; none of it is on screen.
  assert.equal(
    view.container.querySelector('[data-testid="whatsapp-settings"]'),
    null,
  );
  assert.ok(!text.includes("Connect your business number"));
  assert.ok(!text.includes("Details from Meta for Developers"));
});

test("Settings, WhatsApp: with no number linked the way in is the Add page, and it stays to show the webhook address", async () => {
  const origin = "https://api.canary.signalstory.co.za";
  const id = "5195e000-0000-4000-8000-0000000000aa";
  let linked = false;
  const view = mountSettings({
    list: async () => ({
      rows: [row(linked ? "healthy" : "not_connected")],
    }),
    whatsappOverview: async () => overview,
    requestWhatsappCode: async () => {
      linked = true;
      return {
        connectionId: id,
        webhookUrl: `${origin}/hooks/whatsapp/${id}`,
      };
    },
  });
  await rtl.screen.findByRole("button", { name: "Send the code" });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Number"), {
    target: { value: "+27 60 000 0000" },
  });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Name people see"), {
    target: { value: "Signal Story" },
  });
  await rtl.act(async () => {
    rtl.fireEvent.click(
      rtl.screen.getByRole("button", { name: "Send the code" }),
    );
  });
  const field = await rtl.screen.findByLabelText("Webhook address");
  assert.equal(field.value, `${origin}/hooks/whatsapp/${id}`);
  // Back reads the account again: now linked, so the page with the number comes up.
  const back = view.container.querySelector('a[href="#back"]');
  assert.ok(back, "the Add page has Back");
  await rtl.act(async () => {
    rtl.fireEvent.click(back, { button: 0 });
  });
  await rtl.screen.findByText("Number 1");
});

test("Settings, WhatsApp: a page with a linked number opens the Add page from Add a number", async () => {
  mountSettings({
    list: async () => ({ rows: [row("healthy")] }),
    whatsappOverview: async () => overview,
  });
  await rtl.screen.findByText("Number 1");
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Add a number" }));
  await rtl.screen.findByRole("button", { name: "Send the code" });
});

// ---- The webhook address comes from the configured relay -------------------------------------------------------------

test("the webhook address is built from the relay origin the app is configured with", async () => {
  window.colonySignalStory = {
    takeLink: async () => null,
    config: async () => ({
      apiBase: "https://relay.configured.test/",
      packaged: false,
    }),
    onLink: () => () => {},
  };
  try {
    const id = "5195e000-0000-4000-8000-0000000000bb";
    const linked = [];
    const built = app.createAppConnectionsServices("wss://colony.test", {
      colony: {
        status: async () => {
          throw new Error("not used");
        },
        available: async () => [
          {
            wabaId: "waba-1",
            numbers: [
              {
                phoneNumberId: "pn-1",
                displayPhoneNumber: "+27 60 000 0000",
                verifiedName: "Signal Story",
                quality: "green",
                status: "CONNECTED",
                ready: true,
                connectionId: id,
              },
            ],
          },
        ],
        add: async () => {
          throw new Error("not used");
        },
      },
      linkConnection: async (connectionId) => {
        linked.push(connectionId);
      },
    });
    const added = await built.api.requestWhatsappCode({
      number: "+27 60 000 0000",
      name: "Signal Story",
      method: "sms",
    });
    assert.equal(
      added.webhookUrl,
      `https://relay.configured.test/hooks/whatsapp/${id}`,
    );
    assert.deepEqual(linked, [id]);
  } finally {
    window.colonySignalStory = undefined;
  }
});

test("without a relay for the company, adding a number is refused in words", async () => {
  const built = app.createAppConnectionsServices(null);
  await assert.rejects(
    () =>
      built.api.requestWhatsappCode({
        number: "+27 60 000 0000",
        name: "Signal Story",
        method: "sms",
      }),
    /No company is open/u,
  );
});

// ---- Colony's WhatsApp panel is mounted nowhere in the Signal Story app ------------------------------------------------

function sourceFiles(dir) {
  const out = [];
  for (const name of readdirSync(dir)) {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) out.push(...sourceFiles(full));
    else if (/\.(ts|tsx)$/u.test(name) && !/\.test\./u.test(name))
      out.push(full);
  }
  return out;
}

test("no file outside Colony's own folder imports its WhatsApp settings panel, and Settings imports ours", () => {
  const colonyDir = path.join(srcRoot, "features", "whatsapp-outreach");
  const importers = sourceFiles(srcRoot).filter(
    (file) =>
      !file.startsWith(colonyDir) &&
      /WhatsAppSettingsPanel|WhatsAppAddNumbersDialog/u.test(
        readFileSync(file, "utf8"),
      ),
  );
  assert.deepEqual(importers, []);
  const panels = readFileSync(
    path.join(srcRoot, "features", "settings", "ui", "SettingsPanels.tsx"),
    "utf8",
  );
  assert.ok(!panels.includes("WhatsAppSettingsPanel"));
  assert.ok(panels.includes("SettingsWhatsAppSection"));
});

test("every connection route is wrapped in the app's services, and the webhook origin is the relay the app talks to", () => {
  const routes = path.join(srcRoot, "app", "routes");
  for (const name of [
    "settings.connections.github.tsx",
    "settings.connections.cloudflare.tsx",
    "settings.connections.whatsapp.tsx",
    "settings.connections.whatsapp.add.tsx",
  ]) {
    assert.ok(
      readFileSync(path.join(routes, name), "utf8").includes(
        "<AppConnectionsServices>",
      ),
      name,
    );
  }
  const own = readFileSync(
    path.join(here, "AppConnectionsServices.tsx"),
    "utf8",
  );
  assert.ok(own.includes("publicOrigin: ssApiBase"));
  const session = readFileSync(
    path.join(srcRoot, "ss", "auth", "ssSession.ts"),
    "utf8",
  );
  assert.ok(session.includes("createSsApi({ baseUrl: ssApiBase"));
});

test("Settings' services are left alone when a parent already provides some", () => {
  const given = { api: { list: async () => ({ rows: [] }) } };
  let seen;
  function Probe() {
    seen = services.useConnectionsServices();
    return null;
  }
  rtl.render(
    h(
      services.ConnectionsServicesProvider,
      { value: given },
      h(app.AppConnectionsServices, null, h(Probe)),
    ),
  );
  assert.equal(seen, given);
});
