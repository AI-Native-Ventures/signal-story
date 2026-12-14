// client/Preview and client/Posts behaviour: Open my website is a new-tab link that cannot reach back, every other link is
// a link to the view model's address that tells the router, the tabs go to each other, and the posts tab draws exactly the
// posts it was given (none draws the library's empty state). The pixels and the exact copy are checked by
// `pnpm -C portals/client test:screens` (visual entries client/Preview and client/Posts); this file checks what a picture
// cannot. PreviewChange and NotForMe have their own files beside this one.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { PostsVm } from "./Posts.vm.ts";
import type { PreviewVm } from "./Preview.vm.ts";

const fixtures = path.resolve(
  import.meta.dirname,
  "../../../../ui-refs/fixtures/client",
);
const preview: PreviewVm = JSON.parse(
  readFileSync(path.join(fixtures, "Preview.json"), "utf8"),
);
const posts: PostsVm = JSON.parse(
  readFileSync(path.join(fixtures, "Posts.json"), "utf8"),
);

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

type Call = { href: string; type: string | null };

/** Draws a screen and records every onNavigate call (the event is reported by its type, or null when there was none). */
async function draw(which: "preview" | "posts", vm: PreviewVm | PostsVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const calls: Call[] = [];
  const onNavigate = (
    href: string,
    event?: { type: string; preventDefault(): void },
  ) => {
    calls.push({ href, type: event?.type ?? null });
    event?.preventDefault();
  };
  const element = async (next: PreviewVm | PostsVm) => {
    if (which === "preview") {
      const { PreviewScreen } = await import("./Preview.tsx");
      return createElement(PreviewScreen, {
        vm: next as PreviewVm,
        onNavigate,
      });
    }
    const { PostsScreen } = await import("./Posts.tsx");
    return createElement(PostsScreen, { vm: next as PostsVm, onNavigate });
  };
  const view = render(await element(vm));
  // `show` hands the same screen a new view model, as the app does when the data changes.
  const show = async (next: PreviewVm | PostsVm) =>
    view.rerender(await element(next));
  return { ...view, show, calls, fireEvent, body: within(document.body) };
}

test("Preview: one h1, the made-for line, the picture, and the business name in the top bar", async () => {
  const { body } = await draw("preview", preview);
  assert.equal(body.getAllByRole("heading", { level: 1 }).length, 1);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Your new website",
  );
  assert.ok(body.getByText("Made for Kasi Coals. Nothing to pay yet."));
  assert.ok(body.getByText("Kasi Coals"));
  assert.ok(
    body.getByRole("img", { name: "The new Kasi Coals website on a phone" }),
  );
});

test("Open my website is a link to vm.siteUrl that opens a new tab and cannot reach back (noopener noreferrer)", async () => {
  const { body, show } = await draw("preview", preview);
  const link = body.getByRole("link", { name: "Open my website" });
  assert.equal(
    link.getAttribute("href"),
    "https://kasicoals.signalstory.co.za",
  );
  assert.equal(link.getAttribute("target"), "_blank");
  const rel = (link.getAttribute("rel") ?? "").split(/\s+/);
  assert.ok(rel.includes("noopener"), `rel is "${rel.join(" ")}"`);
  assert.ok(rel.includes("noreferrer"), `rel is "${rel.join(" ")}"`);
  await show({ ...preview, siteUrl: "https://mama-zodwa.signalstory.co.za" });
  const next = body.getByRole("link", { name: "Open my website" });
  assert.equal(
    next.getAttribute("href"),
    "https://mama-zodwa.signalstory.co.za",
  );
  assert.equal(next.getAttribute("target"), "_blank");
});

test("Open my website is not handed to the router (it leaves the app)", async () => {
  const { body, calls, fireEvent } = await draw("preview", preview);
  fireEvent.click(body.getByRole("link", { name: "Open my website" }));
  assert.deepEqual(calls, []);
});

test("the four other links go to the view model's addresses and tell the router with the click", async () => {
  const { body, calls, fireEvent } = await draw("preview", preview);
  const names: [string, string][] = [
    ["See the plans, from R500 a month", "/pay/plans"],
    ["Change something", "/preview/change"],
    ["Talk to us", "/call-back"],
    ["Not for me", "/preview/not-for-me"],
  ];
  for (const [name, href] of names) {
    assert.equal(
      body.getByRole("link", { name }).getAttribute("href"),
      href,
      name,
    );
  }
  for (const [name] of names) fireEvent.click(body.getByRole("link", { name }));
  assert.deepEqual(
    calls,
    names.map(([, href]) => ({ href, type: "click" })),
  );
});

test("the plans button follows the price and the addresses of a new view model", async () => {
  const { body, show } = await draw("preview", preview);
  await show({
    ...preview,
    fromPrice: "R650",
    links: { ...preview.links, plans: "/other/plans" },
  });
  const link = body.getByRole("link", {
    name: "See the plans, from R650 a month",
  });
  assert.equal(link.getAttribute("href"), "/other/plans");
  assert.equal(
    body.queryByRole("link", { name: "See the plans, from R500 a month" }),
    null,
  );
});

test("the tabs: My website is picked, My 7 posts goes to the posts address, the picked one does nothing", async () => {
  const { body, calls, fireEvent } = await draw("preview", preview);
  const group = body.getByRole("radiogroup", { name: "Show" });
  assert.equal(group.querySelectorAll('[role="radio"]').length, 2);
  assert.equal(
    body
      .getByRole("radio", { name: "My website" })
      .getAttribute("aria-checked"),
    "true",
  );
  assert.equal(
    body
      .getByRole("radio", { name: "My 7 posts" })
      .getAttribute("aria-checked"),
    "false",
  );
  fireEvent.click(body.getByRole("radio", { name: "My website" }));
  assert.deepEqual(calls, []);
  fireEvent.click(body.getByRole("radio", { name: "My 7 posts" }));
  assert.deepEqual(calls, [{ href: "/preview/posts", type: null }]);
});

test("the tab names its count, for one post and for none", async () => {
  const { body, show } = await draw("preview", preview);
  await show({ ...preview, postCount: 1 });
  assert.ok(body.getByRole("radio", { name: "My 1 post" }));
  await show({ ...preview, postCount: 0 });
  assert.ok(body.getByRole("radio", { name: "My posts" }));
});

test("Posts: exactly 7 cards for the fixture, each with its picture and words", async () => {
  const { body, container } = await draw("posts", posts);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Your first week of posts",
  );
  assert.ok(
    body.getByText("7 posts made for Kasi Coals. Free with either plan."),
  );
  const pictures = body.getAllByRole("img");
  assert.equal(pictures.length, 7);
  assert.deepEqual(
    pictures.map((img) => img.getAttribute("alt")),
    [
      "Post 1: The coals are on",
      "Post 2: Sharing platter",
      "Post 3: Butchery prices",
      "Post 4: DJ from 14:00",
      "Post 5: Choose. Braai. Eat.",
      "Post 6: Coals ready by 10:30",
      "Post 7: R95 solo plate",
    ],
  );
  assert.equal(container.querySelectorAll("li img").length, 7);
  assert.ok(body.getByText("New posts every week"));
  assert.ok(body.getByText("Ready for you to post. Or we post for you."));
});

test("Posts: the card count follows the view model (nothing is seeded once)", async () => {
  const { body, show } = await draw("posts", posts);
  await show({ ...posts, posts: posts.posts.slice(0, 3) });
  assert.equal(body.getAllByRole("img").length, 3);
  assert.ok(
    body.getByText("3 posts made for Kasi Coals. Free with either plan."),
  );
  assert.ok(body.getByRole("radio", { name: "My 3 posts" }));
  await show({ ...posts, posts: posts.posts.slice(0, 1) });
  assert.ok(
    body.getByText("1 post made for Kasi Coals. Free with either plan."),
  );
});

test("Posts: 0 cards shows the library empty state, no pictures and no grid", async () => {
  const { body, container } = await draw("posts", { ...posts, posts: [] });
  assert.equal(body.queryAllByRole("img").length, 0);
  assert.equal(container.querySelectorAll("li").length, 0);
  assert.equal(
    body.getByRole("heading", { level: 2 }).textContent,
    "Your posts are on their way",
  );
  assert.ok(
    body.getByText(
      "We are making them now. We message you when they are ready.",
    ),
  );
  assert.ok(
    container.querySelector(".ss-empty-state"),
    "the library EmptyState is drawn",
  );
  assert.ok(
    body.getByText(
      "Your posts for Kasi Coals are not ready yet. Free with either plan.",
    ),
  );
});

test("Posts: the tabs and footer links work the same as on Preview", async () => {
  const { body, calls, fireEvent } = await draw("posts", posts);
  assert.equal(
    body
      .getByRole("radio", { name: "My 7 posts" })
      .getAttribute("aria-checked"),
    "true",
  );
  fireEvent.click(body.getByRole("radio", { name: "My website" }));
  fireEvent.click(body.getByRole("link", { name: "Not for me" }));
  fireEvent.click(
    body.getByRole("link", { name: "See the plans, from R500 a month" }),
  );
  assert.deepEqual(calls, [
    { href: "/preview", type: null },
    { href: "/preview/not-for-me", type: "click" },
    { href: "/pay/plans", type: "click" },
  ]);
});
