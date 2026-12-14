// client/WeekPosts and client/LastWeek behaviour: this week and an older week read differently, the teaser hides when we
// post for the owner, Copy text writes the post's own text to the clipboard and Save downloads the post's own picture. The
// pixels and the exact copy are checked by `pnpm -C portals/client test:screens` (visual entries client/WeekPosts, LastWeek).
import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { fixtureOf, setupDom } from "../../tests/unit/dom-p4.ts";
import type { WeekPostsActions } from "./WeekPosts.tsx";
import type { WeekPostsVm } from "./WeekPosts.vm.ts";

const dom = setupDom();
const thisWeek = fixtureOf<WeekPostsVm>("WeekPosts");
const olderWeek = fixtureOf<WeekPostsVm>("LastWeek");

async function draw(vm: WeekPostsVm, actions?: WeekPostsActions) {
  const { createElement } = await import("react");
  const { render, within } = await import("@testing-library/react");
  const { WeekPostsScreen } = await import("./WeekPosts.tsx");
  const view = render(createElement(WeekPostsScreen, { vm, actions }));
  const show = (next: WeekPostsVm) =>
    view.rerender(createElement(WeekPostsScreen, { vm: next, actions }));
  return { ...view, show, body: within(document.body) };
}

const originals = {
  navigator: Object.getOwnPropertyDescriptor(globalThis, "navigator"),
  fetch: globalThis.fetch,
};
afterEach(() => {
  if (originals.navigator)
    Object.defineProperty(globalThis, "navigator", originals.navigator);
  globalThis.fetch = originals.fetch;
});

test("this_week: title, sub, label, days read Post on Monday, the teaser, the newer arrow is inert", async () => {
  const { body } = await draw(thisWeek);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Your posts",
  );
  assert.ok(body.getByText("Save the picture, copy the text, then post."));
  assert.ok(body.getByText("December, week 2"));
  assert.ok(body.getByText("All months"));
  for (const day of ["Post on Monday", "Post on Wednesday", "Post on Friday"]) {
    assert.ok(body.getByText(day), day);
  }
  const teaser = body.getByRole("link", {
    name: "Too busy? We post for you for R500 a month",
  });
  assert.equal(teaser.getAttribute("href"), "/billing");
  assert.equal(
    body.getByRole("link", { name: "Older week" }).getAttribute("href"),
    "/posts/week/2026-12-01",
  );
  assert.equal(
    body.queryByRole("link", { name: "Newer week" }),
    null,
    "this is the newest week",
  );
});

test("older_week: the days read Monday, Wednesday, Friday and the label is December, week 1", async () => {
  const { body } = await draw(olderWeek);
  assert.ok(body.getByText("December, week 1"));
  assert.ok(
    body.getByText("Older posts stay here. Save or copy them any time."),
  );
  for (const day of ["Monday", "Wednesday", "Friday"])
    assert.ok(body.getByText(day), day);
  assert.ok(body.queryByText(/Post on/) === null);
  assert.equal(
    body.getByRole("link", { name: "Newer week" }).getAttribute("href"),
    "/posts/week/2026-12-08",
  );
  assert.equal(
    body.queryByRole("link", { name: "Older week" }),
    null,
    "nothing older: the arrow is inert",
  );
});

test("teaser_hidden_when_we_post_is_bought, and its price comes from the view model", async () => {
  const { body, show } = await draw({ ...thisWeek, wePostCents: null });
  assert.ok(body.queryByText(/Too busy/) === null);
  assert.ok(body.getByRole("navigation"), "the tab bar stays");
  show({ ...thisWeek, wePostCents: 65000 });
  assert.ok(body.getByText("Too busy? We post for you for R650 a month"));
});

test("copy_text_writes_to_the_clipboard: each Copy text writes its own post's text", async () => {
  const written: string[] = [];
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    value: {
      clipboard: { writeText: async (text: string) => void written.push(text) },
    },
  });
  const { body } = await draw(thisWeek);
  const { fireEvent, waitFor } = await import("@testing-library/react");
  const buttons = body.getAllByRole("button", { name: "Copy text" });
  assert.equal(buttons.length, 3);
  fireEvent.click(buttons[0] as HTMLElement);
  await waitFor(() =>
    assert.deepEqual(written, [
      "The coals are on. Pick your meat and we braai it.",
    ]),
  );
  fireEvent.click(buttons[2] as HTMLElement);
  await waitFor(() => assert.equal(written.length, 2));
  assert.equal(written[1], "Sunday at Kasi Coals: the DJ starts at 14:00.");
  assert.ok(body.queryByRole("alert") === null);
  assert.equal(body.getByRole("status").textContent, "Text copied");
});

test("save_downloads_the_picture: Save fetches that post's picture and saves it under its file name", async () => {
  const fetched: string[] = [];
  globalThis.fetch = (async (url: string) => {
    fetched.push(String(url));
    return {
      ok: true,
      status: 200,
      blob: async () => new Blob(["webp bytes"]),
    } as Response;
  }) as typeof fetch;
  const clicked: { href: string; download: string }[] = [];
  const proto = dom.window.HTMLAnchorElement.prototype;
  const realClick = proto.click;
  proto.click = function (this: HTMLAnchorElement) {
    clicked.push({ href: this.href, download: this.download });
  };
  try {
    const { body } = await draw(thisWeek);
    const { fireEvent, waitFor } = await import("@testing-library/react");
    fireEvent.click(
      body.getAllByRole("button", { name: "Save" })[1] as HTMLElement,
    );
    await waitFor(() => assert.equal(clicked.length, 1));
    assert.deepEqual(fetched, ["/ui-refs/fixtures/images/sample-post-2.webp"]);
    assert.equal(clicked[0]?.download, "sample-post-2.webp");
    assert.match(clicked[0]?.href ?? "", /^blob:/);
    assert.equal(body.getByRole("status").textContent, "Picture saved");
  } finally {
    proto.click = realClick;
  }
});

test("a refused copy or a failed save says so and does not claim success", async () => {
  const { body } = await draw(thisWeek, {
    copyText: async () => {
      throw new Error("denied");
    },
    savePicture: async () => {
      throw new Error("offline");
    },
  });
  const { fireEvent, waitFor } = await import("@testing-library/react");
  fireEvent.click(
    body.getAllByRole("button", { name: "Copy text" })[0] as HTMLElement,
  );
  await waitFor(() =>
    assert.ok(body.getByText("We could not copy the text. Try again.")),
  );
  assert.equal(body.getByRole("status").textContent, "");
  fireEvent.click(
    body.getAllByRole("button", { name: "Save" })[0] as HTMLElement,
  );
  await waitFor(() =>
    assert.ok(body.getByText("We could not save that picture. Try again.")),
  );
  assert.equal(
    body.queryByText("We could not copy the text. Try again."),
    null,
    "the newest message only",
  );
});

test("a new view model changes the posts (nothing is seeded once)", async () => {
  const { body, show } = await draw(thisWeek);
  assert.ok(
    body.getByText("The coals are on. Pick your meat and we braai it."),
  );
  show(olderWeek);
  assert.equal(
    body.queryByText("The coals are on. Pick your meat and we braai it."),
    null,
  );
  assert.ok(body.getByText("Pick it, we braai it. All prices are per kg."));
});

test("the saved picture is named from its address, or post.webp when it has no file name", async () => {
  const { pictureFileName } = await import("./postActions.ts");
  assert.equal(pictureFileName(""), "post.webp");
  assert.equal(pictureFileName("https://example.test/img/"), "post.webp");
  assert.equal(
    pictureFileName("https://example.test/img/post.webp?size=2#top"),
    "post.webp",
  );
  assert.equal(
    pictureFileName("/ui-refs/fixtures/images/sample-post-1.webp"),
    "sample-post-1.webp",
  );
});

test("Save is refused when the picture cannot be fetched, never a silent success", async () => {
  const { savePicture } = await import("./postActions.ts");
  globalThis.fetch = async () => ({ ok: false, status: 404 }) as Response;
  await assert.rejects(
    () => savePicture("https://example.test/post.webp"),
    /picture fetch failed: 404/,
  );
});

test("a day this build does not know is refused", async () => {
  const bad = {
    ...thisWeek,
    posts: [{ ...(thisWeek.posts[0] as object), day: "someday" }],
  } as unknown as WeekPostsVm;
  const { createElement } = await import("react");
  const { render } = await import("@testing-library/react");
  const { WeekPostsScreen } = await import("./WeekPosts.tsx");
  const quiet = console.error;
  console.error = () => {};
  try {
    assert.throws(
      () => render(createElement(WeekPostsScreen, { vm: bad })),
      /unknown day: someday/,
    );
  } finally {
    console.error = quiet;
  }
});
