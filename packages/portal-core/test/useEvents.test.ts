// The React hook around connectEvents: opens on mount, closes on unmount, reconnects only when the path changes, and
// always calls the newest handlers. Real React in jsdom, a fake EventSource and fake timers.
import assert from "node:assert/strict";
import { afterEach, before, beforeEach, mock, test } from "node:test";
import { JSDOM } from "jsdom";

class FakeEventSource {
  static instances: FakeEventSource[] = [];
  url: string;
  closed = false;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  constructor(url: string) {
    this.url = url;
    FakeEventSource.instances.push(this);
  }
  close() {
    this.closed = true;
  }
}

const dom = new JSDOM("<!doctype html><html><body></body></html>", { url: "http://localhost" });
let renderHook: typeof import("@testing-library/react").renderHook;
let cleanup: typeof import("@testing-library/react").cleanup;
let useEvents: typeof import("../src/useEvents.ts").useEvents;

before(async () => {
  Object.assign(globalThis, {
    window: dom.window,
    document: dom.window.document,
    IS_REACT_ACT_ENVIRONMENT: true,
    EventSource: FakeEventSource,
  });
  ({ renderHook, cleanup } = await import("@testing-library/react"));
  ({ useEvents } = await import("../src/useEvents.ts"));
});

beforeEach(() => {
  FakeEventSource.instances = [];
  mock.timers.enable({ apis: ["setTimeout"] });
});
afterEach(() => {
  cleanup();
  mock.timers.reset();
});

const at = (n: number) => FakeEventSource.instances[n] as FakeEventSource;

test("it opens the stream on mount and closes it on unmount", () => {
  const view = renderHook(() => useEvents("/api/portal/events", () => {}));
  assert.equal(FakeEventSource.instances.length, 1);
  assert.equal(at(0).url, "/api/portal/events");
  assert.equal(at(0).closed, false);
  view.unmount();
  assert.equal(at(0).closed, true);
  at(0).onerror?.();
  mock.timers.tick(60_000);
  assert.equal(FakeEventSource.instances.length, 1, "nothing reconnects after unmount");
});

test("a new path closes the old stream and opens the new one; the same path does not reconnect", () => {
  const view = renderHook(({ path }) => useEvents(path, () => {}), { initialProps: { path: "/a" } });
  view.rerender({ path: "/a" });
  assert.equal(FakeEventSource.instances.length, 1);
  view.rerender({ path: "/b" });
  assert.equal(FakeEventSource.instances.length, 2);
  assert.equal(at(0).closed, true);
  assert.equal(at(1).url, "/b");
});

test("the newest onEvent and onResync are called, without reconnecting", () => {
  const log: string[] = [];
  const view = renderHook(
    ({ tag }) =>
      useEvents(
        "/e",
        (event) => log.push(`${tag}:${event.data}`),
        () => log.push(`${tag}:resync`),
      ),
    { initialProps: { tag: "one" } },
  );
  view.rerender({ tag: "two" });
  assert.equal(FakeEventSource.instances.length, 1, "new handlers do not reconnect");

  at(0).onmessage?.({ data: "paid" });
  assert.deepEqual(log, ["two:paid"]);

  at(0).onerror?.();
  mock.timers.tick(1000);
  at(1).onopen?.();
  assert.deepEqual(log, ["two:paid", "two:resync"], "the resync goes to the newest handler too");
});

test("without onResync a reconnect is fine", () => {
  renderHook(() => useEvents("/e", () => {}));
  at(0).onerror?.();
  mock.timers.tick(1000);
  assert.doesNotThrow(() => at(1).onopen?.());
});
