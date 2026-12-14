// Shared set-up of the DOM tests that sit beside the client screens (src/screens/X.test.tsx): a jsdom window for the whole
// file, the fixture of a board as the view model, and a draw helper. The screens are imported inside each test, after the
// globals exist, as Terms.test.tsx does. Not a screen: the screen scan does not read this folder.
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before } from "node:test";
import { JSDOM } from "jsdom";
import type { ReactNode } from "react";

const repoRoot = path.resolve(import.meta.dirname, "../../../..");

/** The view model of a board: ui-refs/fixtures/client/<board>.json. */
export function fixture<T>(board: string): T {
  return JSON.parse(
    readFileSync(
      path.join(repoRoot, "ui-refs", "fixtures", "client", `${board}.json`),
      "utf8",
    ),
  ) as T;
}

/** Opens a jsdom window before the file's tests, cleans the rendered tree after each, and closes the window at the end. */
export function setupDom(): JSDOM {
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
  return dom;
}

/**
 * Draws an element and returns the Testing Library queries scoped to the page, `fireEvent`, and `show`, which hands the
 * same screen new props the way the app does when its data changes.
 */
export async function draw<P extends object>(
  Screen: (props: P) => ReactNode,
  props: P,
) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const view = render(createElement(Screen as never, props as never));
  const show = (next: P) =>
    view.rerender(createElement(Screen as never, next as never));
  return { ...view, show, fireEvent, within, body: within(document.body) };
}
