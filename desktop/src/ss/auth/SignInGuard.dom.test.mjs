// /signin when the computer is already signed in goes home; in every other stage it shows the page.
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { after, afterEach, before, test } from "node:test";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SignInGuard } = await import("./SignInGuard.tsx");
  return { createElement, ...rtl, SignInGuard };
}

test("a signed-in computer is sent home once, and the Sign in page is not drawn", async () => {
  const t = await tools();
  let homes = 0;
  const goHome = () => {
    homes += 1;
  };
  const view = t.render(
    t.createElement(
      t.SignInGuard,
      { stage: "signed-in", goHome },
      t.createElement("p", null, "the sign in page"),
    ),
  );
  assert.equal(homes, 1);
  assert.equal(t.screen.queryByText("the sign in page"), null);
  view.rerender(
    t.createElement(
      t.SignInGuard,
      { stage: "signed-in", goHome },
      t.createElement("p", null, "the sign in page"),
    ),
  );
  assert.equal(homes, 1, "a re-render does not send it twice");
});

test("every other stage shows the page and does not navigate", async () => {
  const t = await tools();
  for (const stage of ["checking", "signed-out", "first-run", "unreachable"]) {
    let homes = 0;
    const { unmount } = t.render(
      t.createElement(
        t.SignInGuard,
        {
          stage,
          goHome: () => {
            homes += 1;
          },
        },
        t.createElement("p", null, "the sign in page"),
      ),
    );
    assert.ok(t.screen.getByText("the sign in page"), stage);
    assert.equal(homes, 0, stage);
    unmount();
  }
});
