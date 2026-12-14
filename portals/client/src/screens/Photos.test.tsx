// client/Photos behaviour: the copy, Send blocked until a photo or a note, the limits (10 photos, 10_000_000 bytes each,
// JPEG, PNG or HEIC) with their three errors, the camera and library pickers, and the sending and failed states. The pixels
// and the exact copy are checked by `pnpm -C portals/client test:screens` (visual entry client/Photos).
import assert from "node:assert/strict";
import { test } from "node:test";
import { fixtureOf, setupDom } from "../../tests/unit/dom-p4.ts";
import {
  MAX_PHOTO_BYTES,
  MAX_PHOTOS,
  type PhotosSend,
  type PhotosVm,
  canSendPhotos,
  checkPhotos,
  isPhoto,
} from "./Photos.vm.ts";

const dom = setupDom();
const fixture = fixtureOf<PhotosVm>("Photos");

/** A file with the given name, type and size, without allocating the bytes. */
function photo(name: string, type = "image/jpeg", size = 1000): File {
  const file = new dom.window.File(["x"], name, { type });
  Object.defineProperty(file, "size", { value: size });
  return file as unknown as File;
}
const many = (count: number) =>
  Array.from({ length: count }, (_, i) => photo(`p${i}.jpg`));

async function draw(vm: PhotosVm, sent?: PhotosSend[]) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { PhotosScreen } = await import("./Photos.tsx");
  const props = (next: PhotosVm) => ({
    vm: next,
    onSend: (send: PhotosSend) => sent?.push(send),
  });
  const view = render(createElement(PhotosScreen, props(vm)));
  const show = (next: PhotosVm) =>
    view.rerender(createElement(PhotosScreen, props(next)));
  const inputs = () =>
    Array.from(
      view.container.querySelectorAll<HTMLInputElement>("input[type='file']"),
    );
  /** Picks files in the library picker (the second input). */
  const pick = (files: File[]) =>
    fireEvent.change(inputs()[1] as HTMLInputElement, { target: { files } });
  return {
    ...view,
    show,
    fireEvent,
    pick,
    inputs,
    body: within(document.body),
  };
}

test("photos_copy: title, sub, both tiles, the note label and placeholder, Send, the WhatsApp hint", async () => {
  const { body } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Send us photos",
  );
  assert.ok(
    body.getByText("New work, specials, your team. We use them in your posts."),
  );
  assert.ok(body.getByRole("button", { name: "Take a photo" }));
  assert.ok(body.getByRole("button", { name: "Choose photos" }));
  const note = body.getByLabelText("Anything special this month?");
  assert.equal(
    note.getAttribute("placeholder"),
    "A special, an event, a new price",
  );
  assert.ok(body.getByRole("button", { name: "Send" }));
  assert.ok(
    body.getByText("You can also send photos to us on WhatsApp, any time."),
  );
});

test("send_needs_a_photo_or_a_note: blocked with neither, open with a note, open with a photo", async () => {
  const sent: PhotosSend[] = [];
  const { body, fireEvent, pick } = await draw(fixture, sent);
  const send = () => body.getByRole("button", { name: "Send" });
  assert.equal(send().getAttribute("aria-disabled"), "true");
  fireEvent.click(send());
  assert.deepEqual(sent, [], "a blocked Send sends nothing");

  fireEvent.change(body.getByLabelText("Anything special this month?"), {
    target: { value: "   " },
  });
  assert.equal(
    send().getAttribute("aria-disabled"),
    "true",
    "spaces are not a note",
  );

  fireEvent.change(body.getByLabelText("Anything special this month?"), {
    target: { value: "  New price list  " },
  });
  assert.equal(send().getAttribute("aria-disabled"), null);
  fireEvent.click(send());
  assert.deepEqual(sent, [{ files: [], note: "New price list" }]);

  fireEvent.change(body.getByLabelText("Anything special this month?"), {
    target: { value: "" },
  });
  assert.equal(send().getAttribute("aria-disabled"), "true");
  const one = photo("braai.jpg");
  pick([one]);
  assert.equal(send().getAttribute("aria-disabled"), null);
  fireEvent.click(send());
  const all: PhotosSend[] = sent;
  assert.equal(all.length, 2);
  assert.deepEqual(all[1]?.files, [one]);
  assert.equal(all[1]?.note, "");
});

test("limits: ten photos are fine, the eleventh is refused as too_many and nothing from that choice is kept", async () => {
  const { body, pick } = await draw(fixture);
  pick(many(MAX_PHOTOS));
  assert.ok(body.getByText("10 photos ready to send"));
  assert.ok(body.queryByRole("alert") === null);
  pick([photo("one-more.jpg")]);
  assert.equal(
    body.getByRole("alert").textContent,
    "You can send up to 10 photos at once.",
  );
  assert.ok(body.getByText("10 photos ready to send"), "the ten stay");
});

test("limits: a choice that would pass ten is refused whole, 11 at once and 9 then 2", async () => {
  const { body, pick } = await draw(fixture);
  pick(many(11));
  assert.equal(
    body.getByRole("alert").textContent,
    "You can send up to 10 photos at once.",
  );
  assert.ok(
    body.queryByText(/photos? ready to send/) === null,
    "none of the eleven were kept",
  );
  pick(many(9));
  assert.ok(body.getByText("9 photos ready to send"));
  assert.ok(
    body.queryByRole("alert") === null,
    "a good choice clears the message",
  );
  pick(many(2));
  assert.equal(
    body.getByRole("alert").textContent,
    "You can send up to 10 photos at once.",
  );
  assert.ok(body.getByText("9 photos ready to send"));
});

test("limits: 10_000_000 bytes is fine, one more is too_big", async () => {
  const { body, pick } = await draw(fixture);
  pick([photo("exact.jpg", "image/jpeg", MAX_PHOTO_BYTES)]);
  assert.ok(body.getByText("1 photo ready to send"));
  assert.ok(body.queryByRole("alert") === null);
  pick([photo("huge.jpg", "image/jpeg", MAX_PHOTO_BYTES + 1)]);
  assert.equal(
    body.getByRole("alert").textContent,
    "Each photo must be at most 10 MB.",
  );
  assert.ok(body.getByText("1 photo ready to send"));
});

test("a photo problem this build does not know is refused, never drawn as another message", async () => {
  const { problemText } = await import("./Photos.tsx");
  assert.throws(
    () => problemText("bogus" as never),
    /unknown photo problem: bogus/,
  );
});

test("limits: only JPEG, PNG and HEIC, so a GIF, a PDF and a file with no type are not_a_photo", async () => {
  const { body, pick } = await draw(fixture);
  for (const bad of [
    photo("a.gif", "image/gif"),
    photo("b.pdf", "application/pdf"),
    photo("c.txt", ""),
  ]) {
    pick([bad]);
    assert.equal(
      body.getByRole("alert").textContent,
      "We can only use JPEG, PNG or HEIC photos.",
      bad.name,
    );
    assert.ok(body.queryByText(/photos? ready to send/) === null);
  }
  pick([
    photo("ok.png", "image/png"),
    photo("ok.heic", "image/heic"),
    photo("iphone.HEIC", ""),
  ]);
  assert.ok(body.getByText("3 photos ready to send"));
  assert.ok(body.queryByRole("alert") === null);
  pick([photo("ok.jpg"), photo("bad.webp", "image/webp")]);
  assert.equal(
    body.getByRole("alert").textContent,
    "We can only use JPEG, PNG or HEIC photos.",
  );
  assert.ok(
    body.getByText("3 photos ready to send"),
    "one bad file refuses the whole choice",
  );
});

test("the pure checks: errors in order not_a_photo, too_big, too_many", () => {
  assert.equal(
    checkPhotos(0, [{ name: "a.jpg", type: "image/jpeg", size: 1 }]),
    null,
  );
  assert.equal(checkPhotos(10, []), null);
  assert.equal(
    checkPhotos(0, [
      { name: "a.gif", type: "image/gif", size: MAX_PHOTO_BYTES + 1 },
      ...many(12),
    ]),
    "not_a_photo",
  );
  assert.equal(
    checkPhotos(0, [
      { name: "a.jpg", type: "image/jpeg", size: MAX_PHOTO_BYTES + 1 },
      ...many(12),
    ]),
    "too_big",
  );
  assert.equal(checkPhotos(5, many(6)), "too_many");
  assert.equal(checkPhotos(5, many(5)), null);
  assert.equal(isPhoto({ name: "x.JPEG", type: "", size: 1 }), true);
  assert.equal(isPhoto({ name: "x.jpeg.exe", type: "", size: 1 }), false);
  assert.equal(canSendPhotos([], " "), false);
  assert.equal(canSendPhotos([1], ""), true);
});

test("Take a photo opens the camera picker and Choose photos the library picker (several photos)", async () => {
  const opened: HTMLInputElement[] = [];
  const proto = dom.window.HTMLInputElement.prototype;
  const realClick = proto.click;
  proto.click = function (this: HTMLInputElement) {
    opened.push(this);
  };
  try {
    const { body, fireEvent, inputs } = await draw(fixture);
    const [camera, library] = inputs() as [HTMLInputElement, HTMLInputElement];
    assert.equal(camera.getAttribute("capture"), "environment");
    assert.equal(camera.multiple, false);
    assert.equal(library.multiple, true);
    assert.match(camera.accept, /image\/heic/);
    fireEvent.click(body.getByRole("button", { name: "Take a photo" }));
    assert.deepEqual(opened, [camera]);
    fireEvent.click(body.getByRole("button", { name: "Choose photos" }));
    assert.deepEqual(opened, [camera, library]);
  } finally {
    proto.click = realClick;
  }
});

test("a photo from the camera joins the ones already chosen, and Remove them clears the photos and the message", async () => {
  const { body, fireEvent, inputs, pick } = await draw(fixture);
  pick(many(2));
  fireEvent.change(inputs()[0] as HTMLInputElement, {
    target: { files: [photo("shot.jpg")] },
  });
  assert.ok(body.getByText("3 photos ready to send"));
  pick([photo("bad.gif", "image/gif")]);
  assert.ok(body.getByRole("alert"));
  fireEvent.click(body.getByRole("button", { name: "Remove them" }));
  assert.ok(body.queryByText(/photos? ready to send/) === null);
  assert.ok(body.queryByRole("alert") === null);
  assert.equal(
    body.getByRole("button", { name: "Send" }).getAttribute("aria-disabled"),
    "true",
  );
});

test("while sending, Send shows its busy look and a tap does nothing; after a failure it says so", async () => {
  const sent: PhotosSend[] = [];
  const { body, fireEvent, pick, show } = await draw(
    { ...fixture, sending: true },
    sent,
  );
  pick([photo("a.jpg")]);
  const send = body.getByRole("button", { name: "Send" });
  assert.equal(send.getAttribute("aria-busy"), "true");
  fireEvent.click(send);
  assert.deepEqual(sent, []);
  show({ ...fixture, sending: false, sendFailed: true });
  assert.ok(body.getByText("We could not send that. Try again."));
  assert.ok(
    body.getByText("1 photo ready to send"),
    "the photos and note are kept for another try",
  );
  fireEvent.click(body.getByRole("button", { name: "Send" }));
  assert.equal(sent.length, 1);
});
