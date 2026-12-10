// The shared save state of the Settings screens (useSettingsDraft): the 403 flag, the wrapped save and the "unplaced" rule.
// The screens' own tests (SettingsPlans, SettingsBiz, SettingsPayfast) drive the same code through their banners.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let useSettingsDraft;
let SettingsSaveError;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  ({ useSettingsDraft } = await import("./useSettingsDraft.ts"));
  ({ SettingsSaveError } = await import("./settingsSave.ts"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const vm = { name: "Signal Story" };
const hook = () =>
  rtl.renderHook(() => useSettingsDraft(vm, (v) => ({ name: v.name })));
const forbiddenError = () => Object.assign(new Error("no"), { status: 403 });
const refuse = (h) =>
  rtl.act(() =>
    h.result.current.saveChanges({ a: 1 }, () =>
      Promise.reject(forbiddenError()),
    ),
  );
const rename = (h, name) =>
  rtl.act(() => h.result.current.edit((d) => ({ ...d, name })));

test("a 403 sets forbidden, keeps the draft, and an edit, Undo or the next Save takes it away", async () => {
  const h = hook();
  rename(h, "Other");
  await refuse(h);
  assert.equal(h.result.current.forbidden, true);
  assert.equal(h.result.current.draft.name, "Other");
  assert.equal(h.result.current.visible, true);
  assert.equal(
    h.result.current.unplaced(new Set()),
    false,
    "a 403 has its own banner",
  );

  rename(h, "Third");
  assert.equal(h.result.current.forbidden, false, "an edit clears it");

  await refuse(h);
  assert.equal(h.result.current.forbidden, true);
  rtl.act(() => h.result.current.undo());
  assert.equal(h.result.current.forbidden, false, "Undo clears it");

  rename(h, "Fourth");
  await refuse(h);
  await rtl.act(() => h.result.current.saveChanges({ a: 1 }, () => undefined));
  assert.equal(h.result.current.forbidden, false, "the next Save clears it");
});

test("saveChanges sends the patch once, and sends nothing for an empty patch", async () => {
  const h = hook();
  const sent = [];
  rename(h, "Other");
  await rtl.act(() =>
    h.result.current.saveChanges({ a: 1 }, (patch) => sent.push(patch)),
  );
  assert.deepEqual(sent, [{ a: 1 }]);
  assert.equal(
    h.result.current.visible,
    false,
    "a saved draft is the new saved copy",
  );

  rename(h, "Again");
  await rtl.act(() =>
    h.result.current.saveChanges({}, (patch) => sent.push(patch)),
  );
  assert.equal(sent.length, 1, "an empty patch sends nothing");
});

test("a refusal naming a field the screen does not show, or none, is unplaced; one it shows is not", async () => {
  const h = hook();
  rename(h, "Other");
  await rtl.act(() =>
    h.result.current.saveChanges({ a: 1 }, () =>
      Promise.reject(new SettingsSaveError({ "x.shown": "Bad" })),
    ),
  );
  assert.equal(h.result.current.unplaced(new Set(["x.shown"])), false);
  assert.equal(h.result.current.unplaced(new Set(["y.other"])), true);

  rename(h, "Third");
  await rtl.act(() =>
    h.result.current.saveChanges({ a: 1 }, () =>
      Promise.reject(new Error("boom")),
    ),
  );
  assert.equal(h.result.current.unplaced(new Set(["x.shown"])), true);
  assert.equal(h.result.current.forbidden, false);
});
