import assert from "node:assert/strict";
import test from "node:test";
import { createBrowserSendRulesIpcHandler } from "./send-rules-ipc.mjs";

function fixture() {
  const frame = { url: "signalstory://app/" };
  const contents = { id: 42, mainFrame: frame };
  const windows = new Map([
    [42, { label: "main", window: { webContents: contents } }],
    [43, { label: "settings", window: { webContents: contents } }],
  ]);
  const changes = [];
  const calls = [];
  const sendRules = {
    async list(businessId) {
      calls.push(["list", businessId]);
      return ["https://web.whatsapp.com"];
    },
    async remove(businessId, origin) {
      calls.push(["remove", businessId, origin]);
      return [];
    },
  };
  const host = {
    async confirmWithSendRule(input) {
      calls.push(["confirm-send", input]);
      return { resolved: true, origins: [input.origin] };
    },
  };
  const ipc = createBrowserSendRulesIpcHandler({
    windows,
    trusted: (url) => url === "signalstory://app/",
    getHost: () => host,
    sendRules,
    onChange: (change) => changes.push(change),
  });
  return { ipc, frame, contents, changes, calls };
}

test("send-rule IPC exposes list, removal and a pending-card confirmation only", async () => {
  const f = fixture();
  const event = { sender: f.contents, senderFrame: f.frame };
  assert.deepEqual(await f.ipc(event, "list", { businessId: "biz-1" }), [
    "https://web.whatsapp.com",
  ]);
  assert.deepEqual(
    await f.ipc(event, "remove", {
      businessId: "biz-1",
      origin: "https://web.whatsapp.com",
    }),
    [],
  );
  assert.deepEqual(f.changes, [{ businessId: "biz-1", origins: [] }]);
  assert.deepEqual(
    await f.ipc(event, "confirm-send", {
      actionId: "11111111-1111-4111-8111-111111111111",
      businessId: "biz-1",
      origin: "https://web.whatsapp.com",
    }),
    { resolved: true, origins: ["https://web.whatsapp.com"] },
  );
  assert.deepEqual(f.changes.at(-1), {
    businessId: "biz-1",
    origins: ["https://web.whatsapp.com"],
  });
  assert.deepEqual(f.calls.at(-1), [
    "confirm-send",
    {
      actionId: "11111111-1111-4111-8111-111111111111",
      businessId: "biz-1",
      origin: "https://web.whatsapp.com",
      senderId: 42,
    },
  ]);
  await assert.rejects(
    f.ipc(event, "add", {
      businessId: "biz-1",
      origin: "https://other.example",
    }),
    /Unsupported/u,
  );
});

test("send-rule IPC rejects other windows, subframes and untrusted documents", async () => {
  const f = fixture();
  await assert.rejects(
    f.ipc({ sender: { id: 43 }, senderFrame: f.frame }, "list", {
      businessId: "biz-1",
    }),
    /Untrusted/u,
  );
  await assert.rejects(
    f.ipc({ sender: f.contents, senderFrame: { url: f.frame.url } }, "remove", {
      businessId: "biz-1",
      origin: "https://web.whatsapp.com",
    }),
    /Untrusted/u,
  );
  f.frame.url = "https://web.whatsapp.com/";
  await assert.rejects(
    f.ipc({ sender: f.contents, senderFrame: f.frame }, "remove", {
      businessId: "biz-1",
      origin: "https://web.whatsapp.com",
    }),
    /Untrusted/u,
  );
});
