// A browser for the entry screens' DOM tests (apply, voice, sign in): one jsdom document, set up before the first test and
// closed after the last, and the testing library loaded only once the document exists (it reads `document` when it loads).
// A test file calls `installDom()` once at the top and `await testing()` inside a test.
import { after, afterEach, before } from "node:test";
import { JSDOM } from "jsdom";

/** Sets up a jsdom document as the globals React and the testing library read. Call once per test file, at the top. */
export function installDom(): JSDOM {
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

/** The testing library, once the document exists. */
export const testing = () => import("@testing-library/react");
