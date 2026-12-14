// Shared set-up for the DOM tests of the team screens: one jsdom per test file (node --test runs every file in its own
// process), the fixture of a board by name, and `draw` that renders a screen and hands back the Testing Library helpers.
// This file is not a test itself (the test glob is *.test.ts), so the screen rules scan never sees it.
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before } from "node:test";
import { JSDOM } from "jsdom";
import type { ComponentType } from "react";

const FIXTURES = path.resolve(
  import.meta.dirname,
  "../../../../ui-refs/fixtures/entrepreneur",
);

/** The view model the pixel check draws for this board: the fixture JSON, typed by the caller. */
export function fixture<T>(board: string): T {
  return JSON.parse(
    readFileSync(path.join(FIXTURES, `${board}.json`), "utf8"),
  ) as T;
}

/** Call once at the top of a test file: puts a jsdom window in the globals and cleans the DOM after each test. */
export function installDom(): void {
  const dom = new JSDOM("<!doctype html><html><body></body></html>", {
    url: "http://localhost",
  });
  before(() => {
    Object.assign(globalThis, {
      document: dom.window.document,
      window: dom.window,
      HTMLElement: dom.window.HTMLElement,
      Node: dom.window.Node,
      IS_REACT_ACT_ENVIRONMENT: true,
    });
  });
  afterEach(async () => {
    const { cleanup } = await import("@testing-library/react");
    cleanup();
  });
  after(() => dom.window.close());
}

/** Renders `Screen` with `props`. `show` hands the same screen new props, as the app does when the view model changes. */
export async function draw<P extends object>(
  Screen: ComponentType<P>,
  props: P,
) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const view = rtl.render(createElement(Screen, props));
  return {
    ...view,
    act: rtl.act,
    fireEvent: rtl.fireEvent,
    waitFor: rtl.waitFor,
    body: rtl.within(document.body),
    show: (next: P) => view.rerender(createElement(Screen, next)),
  };
}

/** A click that the wiring can cancel: records the path and stops the browser from following the link. */
export function recorder(): {
  paths: string[];
  onNavigate: (path: string, event: { preventDefault(): void }) => void;
} {
  const paths: string[] = [];
  return {
    paths,
    onNavigate: (path, event) => {
      paths.push(path);
      event.preventDefault();
    },
  };
}
