// What the DOM tests of the call screens (src/screens/Brief.test.tsx and the others of the same batch) share: a jsdom page
// for React, the fixture of a board, and `draw`, which renders a screen into it. Kept out of src/screens, where every
// file is scanned for the screen rules (no testing tools in a screen).
import { readFileSync } from "node:fs";
import path from "node:path";
import { JSDOM } from "jsdom";

/** The view model of a board, from its fixture (ui-refs/fixtures/entrepreneur/<Board>.json). */
export function fixture<T>(board: string): T {
  const file = path.resolve(
    import.meta.dirname,
    "../../../../ui-refs/fixtures/entrepreneur",
    `${board}.json`,
  );
  return JSON.parse(readFileSync(file, "utf8")) as T;
}

/** A page for React to render into. Call `install()` in `before`, `close()` in `after` and `cleanup()` in `afterEach`. */
export function domPage() {
  const dom = new JSDOM("<!doctype html><html><body></body></html>", {
    url: "http://localhost",
  });
  return {
    window: dom.window,
    install() {
      Object.assign(globalThis, {
        document: dom.window.document,
        window: dom.window,
        HTMLElement: dom.window.HTMLElement,
        Node: dom.window.Node,
        IS_REACT_ACT_ENVIRONMENT: true,
      });
    },
    async cleanup() {
      const { cleanup } = await import("@testing-library/react");
      cleanup();
    },
    close() {
      dom.window.close();
    },
  };
}

export async function testing() {
  const react = await import("react");
  const library = await import("@testing-library/react");
  return { createElement: react.createElement, ...library };
}
